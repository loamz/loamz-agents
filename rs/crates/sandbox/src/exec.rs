//! Process lifecycle adapted from Loamz Data's runner (exec.rs): one runsc container with a bounded pipe and force-delete path.

use std::{
    fs::{self, File},
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde::Deserialize;
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    task::JoinHandle,
    time::timeout,
};

use crate::{
    Error, ExecRequest, ExecResult, Mount, check,
    files::{Bundle, Snapshot, clean_bundle, directory, runtime_error},
    spec::{self, Limits},
};

const START_LIMIT: Duration = Duration::from_secs(15);
const STOP_LIMIT: Duration = Duration::from_secs(5);
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

#[derive(Clone, Copy, Debug, Default)]
pub enum Platform {
    #[default]
    Systrap,
    Ptrace,
}

impl Platform {
    fn argument(self) -> &'static str {
        match self {
            Self::Systrap => "--platform=systrap",
            Self::Ptrace => "--platform=ptrace",
        }
    }
}

pub struct Runtime {
    pub runsc: PathBuf,
    pub rootfs: PathBuf,
    pub state: PathBuf,
    pub data_root: OwnedFd,
    pub platform: Platform,
    pub limits: Limits,
    pub cgroup_parent: Option<PathBuf>,
    pub uid: u32,
    pub healthy: AtomicBool,
    pub _lock: File,
}

impl Runtime {
    fn base(&self) -> Command {
        let mut command = Command::new(&self.runsc);
        command
            .env_clear()
            .arg("--network=none")
            .arg("--host-uds=none")
            .arg("--directfs=false")
            .arg("--overlay2=none")
            .arg(self.platform.argument())
            .arg("--root")
            .arg(self.state.join("runsc"))
            .kill_on_drop(true);
        if self.cgroup_parent.is_none() {
            command.args(["--rootless", "--ignore-cgroups"]);
        }
        command
    }

    async fn control(&self, action: &str, id: &str) -> Result<(), Error> {
        let mut command = self.base();
        command
            .args([action, id])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if matches!(timeout(STOP_LIMIT, command.status()).await, Ok(Ok(status)) if status.success())
        {
            Ok(())
        } else {
            Err(Error::Gone)
        }
    }

    async fn delete(&self, id: &str) -> bool {
        let mut command = self.base();
        command
            .args(["delete", "--force", id])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let deleted = matches!(timeout(STOP_LIMIT, command.status()).await, Ok(Ok(status)) if status.success());
        if !deleted {
            self.healthy.store(false, Ordering::Release);
            tracing::error!("runsc could not delete a sandbox");
        }
        deleted
    }

    pub async fn recover(&self) -> Result<(), Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Container {
            id: String,
        }
        let output = timeout(
            START_LIMIT,
            self.base().args(["list", "--format=json"]).output(),
        )
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(runtime_error)?;
        if !output.status.success() {
            return Err(Error::Unavailable);
        }
        // An empty list in some runsc releases is JSON null.
        let containers: Option<Vec<Container>> =
            serde_json::from_slice(&output.stdout).map_err(|_| Error::Unavailable)?;
        for container in containers.unwrap_or_default() {
            if !owned_id(&container.id) || !self.delete(&container.id).await {
                return Err(Error::Unavailable);
            }
        }
        for entry in fs::read_dir(&self.state).map_err(runtime_error)? {
            let entry = entry.map_err(runtime_error)?;
            if entry.file_name().to_str().is_some_and(owned_id) {
                for i in 0..9 {
                    let bind = entry.path().join(format!("bind-{i}"));
                    let _ = rustix::mount::unmount(&bind, rustix::mount::UnmountFlags::DETACH);
                    let _ = fs::remove_dir(bind);
                }
                clean_bundle(&entry.path());
            }
        }
        Ok(())
    }

    pub async fn start(&self, mounts: &[Mount]) -> Result<Worker, Error> {
        let id = format!("session-{}", uuid::Uuid::new_v4().simple());
        let uid = if self.cgroup_parent.is_some() {
            self.uid
        } else {
            0
        };
        let cgroup = self.cgroup_parent.as_ref().map(|path| path.join(&id));
        let bundle = Bundle::new(self.state.join(&id), &self.data_root, mounts, uid)?;
        let config = spec::oci_config(&spec::Sandbox {
            rootfs: &self.rootfs,
            mounts: &bundle.mounts,
            uid,
            limits: self.limits,
            cgroup_path: cgroup.as_deref(),
        });
        let path = bundle.path.join("config.json");
        let encoded = serde_json::to_vec(&config).map_err(|_| Error::Unavailable)?;
        fs::write(&path, encoded).map_err(runtime_error)?;
        let on_disk: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).map_err(runtime_error)?)
                .map_err(|_| Error::Unavailable)?;
        if !check::verify(&on_disk, uid, cgroup.is_some()) {
            return Err(Error::Unavailable);
        }

        let pid_path = bundle.path.join("sentry.pid");
        let mut run = self.base();
        let child = run
            .arg("run")
            .arg("--bundle")
            .arg(&bundle.path)
            .arg("--pid-file")
            .arg(&pid_path)
            .arg(&id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(runtime_error)?;
        let mut worker = Worker::new(id, bundle, child, self.limits.output_bytes);
        let ready = timeout(START_LIMIT, worker.ready())
            .await
            .is_ok_and(|r| r.is_ok());
        let limited = match cgroup.as_deref() {
            Some(path) if ready => verify_limits(path, &pid_path, self.limits).await,
            _ => cgroup.is_none(),
        };
        if !ready || !limited || self.control("pause", &worker.id).await.is_err() {
            let diagnostic = worker.stop(self).await;
            tracing::error!(runtime = %diagnostic, "gVisor failed readiness or cgroup verification");
            return Err(Error::Unavailable);
        }
        Ok(worker)
    }
}

fn owned_id(id: &str) -> bool {
    id.strip_prefix("session-")
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

async fn verify_limits(path: &Path, pid_path: &Path, limits: Limits) -> bool {
    let group = Path::new(CGROUP_ROOT).join(path.strip_prefix("/").unwrap_or(path));
    // The run command may write its PID file just after the guest sends readiness.
    for _ in 0..20 {
        if limits_active(&group, pid_path, limits) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tracing::error!(?group, "host did not apply the session's cgroup v2 limits");
    false
}

/// Logs a session that ran into its host limits: the cgroup's own counts of processes killed for memory and forks refused.
fn report_limits_hit(path: &Path) {
    let group = Path::new(CGROUP_ROOT).join(path.strip_prefix("/").unwrap_or(path));
    let count = |file: &str, name: &str| {
        fs::read_to_string(group.join(file))
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok())
            })
            .unwrap_or_default()
    };
    let (out_of_memory, out_of_tasks) = (
        count("memory.events", "oom_kill "),
        count("pids.events", "max "),
    );
    if out_of_memory > 0 || out_of_tasks > 0 {
        tracing::error!(
            out_of_memory,
            out_of_tasks,
            ?group,
            "a sandbox hit its host limits"
        );
    }
}

fn limits_active(group: &Path, pid_path: &Path, limits: Limits) -> bool {
    let read = |file| fs::read_to_string(group.join(file));
    let same =
        |file, expected: u64| read(file).is_ok_and(|text| text.trim().parse() == Ok(expected));
    let found_cpu = read("cpu.max").is_ok_and(|text| {
        let mut fields = text.split_whitespace().map(str::parse::<u64>);
        fields.next() == Some(Ok(limits.cpu_millis * 100))
            && fields.next() == Some(Ok(100_000))
            && fields.next().is_none()
    });
    let present = fs::read_to_string(pid_path)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .is_some_and(|pid| {
            read("cgroup.procs").is_ok_and(|text| text.lines().any(|line| line.parse() == Ok(pid)))
        });
    same("memory.max", limits.memory_bytes)
        && same("memory.swap.max", 0)
        && same("pids.max", limits.host_tasks())
        && found_cpu
        && present
}

pub fn cgroup_parent(path: Option<PathBuf>) -> std::io::Result<PathBuf> {
    if !rustix::process::geteuid().is_root() {
        return Err(std::io::Error::other(
            "production mode requires root with a writable cgroup v2 subtree",
        ));
    }
    let path = path.unwrap_or_else(|| PathBuf::from("/"));
    if !path.is_absolute()
        || path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return Err(std::io::Error::other(
            "cgroup parent must be absolute within cgroup v2",
        ));
    }
    let group = Path::new(CGROUP_ROOT).join(path.strip_prefix("/").unwrap_or(&path));
    let controllers = fs::read_to_string(group.join("cgroup.controllers"))?;
    if !["cpu", "memory", "pids"]
        .iter()
        .all(|required| controllers.split_whitespace().any(|name| name == *required))
    {
        return Err(std::io::Error::other(
            "the cgroup parent needs cpu, memory and pids controllers",
        ));
    }
    Ok(path)
}

pub struct Worker {
    id: String,
    bundle: Bundle,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    runtime_stderr: Option<JoinHandle<Vec<u8>>>,
    output_bytes: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ok: bool,
    stdout: String,
    stderr: String,
    truncated: bool,
}

impl Worker {
    fn new(id: String, bundle: Bundle, mut child: Child, output_bytes: usize) -> Self {
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map(BufReader::new);
        // Keep a small fixed tail of startup diagnostics separate from anything returned to callers.
        let runtime_stderr = child.stderr.take().map(|mut stderr| {
            tokio::spawn(async move {
                let mut first = Vec::new();
                let mut buf = [0u8; 4096];
                while let Ok(n @ 1..) = stderr.read(&mut buf).await {
                    let keep = (4096usize - first.len()).min(n);
                    first.extend_from_slice(&buf[..keep]);
                }
                first
            })
        });
        Self {
            id,
            bundle,
            child,
            stdin,
            stdout,
            runtime_stderr,
            output_bytes,
        }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        let stdout = self.stdout.as_mut().ok_or(Error::Unavailable)?;
        let reply = read_frame(stdout, 64).await?;
        let ready: serde_json::Value =
            serde_json::from_slice(&reply).map_err(|_| Error::Unavailable)?;
        if ready != serde_json::json!({"ready": true}) {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    pub async fn execute(
        &mut self,
        runtime: &Runtime,
        request: ExecRequest,
    ) -> Result<ExecResult, Error> {
        let duration = Duration::from_millis(request.timeout_ms);
        timeout(duration, self.call(runtime, request))
            .await
            .map_err(|_| Error::Timeout)?
    }

    async fn call(&mut self, runtime: &Runtime, request: ExecRequest) -> Result<ExecResult, Error> {
        if self.child.try_wait().map_err(runtime_error)?.is_some() {
            return Err(Error::Gone);
        }
        let before = self.snapshot().await?;
        runtime.control("resume", &self.id).await?;
        let mut wire = serde_json::to_vec(&request).map_err(|_| Error::Unavailable)?;
        wire.push(b'\n');
        self.stdin
            .as_mut()
            .ok_or(Error::Gone)?
            .write_all(&wire)
            .await
            .map_err(|_| Error::Gone)?;
        let stdout = self.stdout.as_mut().ok_or(Error::Gone)?;
        let frame = read_frame(stdout, self.output_bytes * 6 + 1024).await?;
        let mut reply: Reply = serde_json::from_slice(&frame).map_err(|_| Error::Gone)?;
        // The guest's response is untrusted. Enforce the byte budget after JSON and UTF-8 decoding.
        let truncated = trim(&mut reply.stdout, self.output_bytes / 2)
            | trim(&mut reply.stderr, self.output_bytes / 2);
        // Freeze the whole sandbox, including guest background work, between calls.
        runtime.control("pause", &self.id).await?;
        let (files, omitted) = before.changes(self.snapshot().await?);
        Ok(ExecResult {
            ok: reply.ok,
            stdout: reply.stdout,
            stderr: reply.stderr,
            truncated: reply.truncated || truncated || omitted,
            files,
        })
    }

    async fn snapshot(&self) -> Result<Snapshot, Error> {
        let fd = self.bundle.workspace.as_ref().ok_or(Error::Unavailable)?;
        let fd = rustix::io::dup(fd).map_err(|e| runtime_error(e.into()))?;
        tokio::task::spawn_blocking(move || Snapshot::read(&fd))
            .await
            .map_err(|_| Error::Unavailable)
    }

    pub async fn stop(mut self, runtime: &Runtime) -> String {
        if let Some(parent) = &runtime.cgroup_parent {
            report_limits_hit(&parent.join(&self.id));
        }
        let deleted = runtime.delete(&self.id).await;
        if timeout(STOP_LIMIT, self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
        let diagnostic = if let Some(mut reader) = self.runtime_stderr.take() {
            if let Ok(Ok(log)) = timeout(Duration::from_millis(100), &mut reader).await {
                log
            } else {
                reader.abort();
                Vec::new()
            }
        } else {
            Vec::new()
        };
        if !deleted {
            // Preserve the bundle for recovery by the next service instance.
            self.bundle.preserve();
        }
        String::from_utf8_lossy(&diagnostic).into_owned()
    }
}

// Read only one complete frame and never allocate past the declared cap, even if the guest sends no newline.
async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
    limit: usize,
) -> Result<Vec<u8>, Error> {
    let mut frame = Vec::new();
    loop {
        let buf = reader.fill_buf().await.map_err(|_| Error::Gone)?;
        if buf.is_empty() {
            return Err(Error::Gone);
        }
        let end = buf.iter().position(|b| *b == b'\n');
        let count = end.map_or(buf.len(), |pos| pos + 1);
        if frame.len() + count > limit {
            return Err(Error::Gone);
        }
        frame.extend_from_slice(&buf[..count]);
        reader.consume(count);
        if end.is_some() {
            return Ok(frame);
        }
    }
}

fn trim(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    text.truncate(text.floor_char_boundary(limit));
    true
}

pub fn open_root(path: &Path) -> Result<OwnedFd, Error> {
    directory(path).map_err(runtime_error)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounded_frame_preserves_the_next_reply() {
        let mut pipe = BufReader::new(b"a\nb\n".as_slice());
        assert_eq!(read_frame(&mut pipe, 2).await.unwrap(), b"a\n");
        assert_eq!(read_frame(&mut pipe, 2).await.unwrap(), b"b\n");
        let mut long = BufReader::new(b"aaaaaaaaaaaaaaaa".as_slice());
        assert_eq!(read_frame(&mut long, 4).await, Err(Error::Gone));
    }

    #[test]
    fn live_checks_require_every_controller_and_sentry_membership() {
        let group = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&group).unwrap();
        let pid = group.join("pid");
        let limits = Limits::default();
        let files = [
            ("cpu.max", "100000 100000"),
            ("memory.max", "1073741824"),
            ("memory.swap.max", "0"),
            ("pids.max", "768"),
            ("cgroup.procs", "3311\n42\n"),
            ("pid", "42\n"),
        ];
        for (path, value) in files {
            fs::write(group.join(path), value).unwrap();
        }
        assert!(limits_active(&group, &pid, limits));
        for (path, value) in files {
            fs::write(group.join(path), "max").unwrap();
            assert!(!limits_active(&group, &pid, limits), "{path}");
            fs::write(group.join(path), value).unwrap();
        }
        fs::remove_dir_all(group).unwrap();
    }

    #[test]
    fn trims_at_a_utf8_boundary() {
        let mut text = "abcéë".to_owned();
        assert!(trim(&mut text, 4));
        assert_eq!(text, "abc");
    }
}
