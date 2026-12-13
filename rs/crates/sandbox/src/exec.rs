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
use tokio::{process::Command, time::timeout};
mod cgroup;
mod worker;
pub use cgroup::cgroup_parent;
use cgroup::verify_limits;

pub use worker::Worker;

use crate::{
    Error, Mount, check,
    files::{Bundle, clean_bundle, directory, runtime_error},
    spec::{self, Limits},
};

const START_LIMIT: Duration = Duration::from_secs(15);
const STOP_LIMIT: Duration = Duration::from_secs(5);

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

pub fn open_root(path: &Path) -> Result<OwnedFd, Error> {
    directory(path).map_err(runtime_error)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{
        Error, Limits,
        cgroup::limits_active,
        fs,
        worker::{read_frame, trim},
    };
    use tokio::io::BufReader;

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
