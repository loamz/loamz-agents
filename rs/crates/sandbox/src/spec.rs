//! OCI layout adapted from Loamz Data's runner (spec.rs). The interpreter receives only its own files and a fixed environment.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const SANDBOX_UID: u32 = 65534;
pub const TMP_BYTES: u64 = 64 << 20;
pub const ENV: &[&str] = &[
    "PATH=/usr/local/bin:/usr/bin:/bin",
    "HOME=/workspace",
    "LANG=C.UTF-8",
    "TMPDIR=/tmp",
    // Numeric libraries start a thread for each CPU of the host and reserve memory for each: on a machine with many, `import numpy`
    // alone passes the memory limit. The guest has about one CPU anyway.
    "OPENBLAS_NUM_THREADS=1",
    "OMP_NUM_THREADS=1",
    "MKL_NUM_THREADS=1",
    "NUMEXPR_NUM_THREADS=1",
    // Plots are drawn to files; the library's cache goes to the guest's own /tmp.
    "MPLBACKEND=Agg",
    "MPLCONFIGDIR=/tmp/matplotlib",
];
pub const CAPABILITIES: &[&str] = &[
    "bounding",
    "effective",
    "inheritable",
    "permitted",
    "ambient",
];
pub const NAMESPACES: &[&str] = &["pid", "network", "ipc", "uts", "mount"];
pub const PYTHON: &str = "/usr/local/bin/python3";
pub const BOOTSTRAP: &str = include_str!("session.py");
pub const BIND_OPTIONS: &[&str] = &["bind", "nosuid", "nodev", "noexec"];

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub memory_bytes: u64,
    /// Processes and threads the code may have. gVisor refuses the next one with an ordinary error.
    pub processes: u64,
    pub cpu_millis: u64,
    pub output_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 1 << 30,
            processes: 64,
            cpu_millis: 1000,
            output_bytes: 256 << 10,
        }
    }
}

/// gVisor itself uses some forty host tasks when idle and about eight for each process of the guest (measured with `ptrace`).
const HOST_TASKS_IDLE: u64 = 128;
const HOST_TASKS_PER_PROCESS: u64 = 10;
/// About 10 MiB of real memory for each process, whatever it holds (measured with `ptrace`), over what an idle sandbox takes.
const MEMORY_PER_PROCESS: u64 = 12 << 20;
const MEMORY_IDLE: u64 = 128 << 20;

impl Limits {
    /// The cgroup's `pids.max`: a backstop above what the guest's own limit can ever cost. Were it the tighter of the two, the
    /// sandbox would die where the code should have been refused.
    #[must_use]
    pub fn host_tasks(self) -> u64 {
        HOST_TASKS_IDLE + HOST_TASKS_PER_PROCESS * self.processes
    }

    #[must_use]
    pub fn valid(self) -> bool {
        ((128 << 20)..=(8 << 30)).contains(&self.memory_bytes)
            && (8..=256).contains(&self.processes)
            // The process limit must be what stops a process bomb: were memory to run out first, the sandbox would die instead.
            && self.processes * MEMORY_PER_PROCESS + MEMORY_IDLE <= self.memory_bytes
            && self.memory_bytes.is_multiple_of(1 << 20)
            && (10..=8000).contains(&self.cpu_millis)
            && (1024..=(1 << 20)).contains(&self.output_bytes)
    }
}

pub struct Bind {
    pub source: PathBuf,
    pub target: String,
    pub read_only: bool,
}

pub struct Sandbox<'a> {
    pub rootfs: &'a Path,
    pub mounts: &'a [Bind],
    pub uid: u32,
    pub limits: Limits,
    pub cgroup_path: Option<&'a Path>,
}

fn bind(mount: &Bind) -> Value {
    let mut options = BIND_OPTIONS.to_vec();
    options.push(if mount.read_only { "ro" } else { "rw" });
    json!({"destination": mount.target, "type": "bind", "source": mount.source, "options": options})
}

pub fn oci_config(s: &Sandbox<'_>) -> Value {
    let mut mounts = vec![
        json!({"destination": "/proc", "type": "proc", "source": "proc", "options": ["nosuid", "nodev", "noexec"]}),
        json!({"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "noexec", format!("size={TMP_BYTES}"), "mode=1777"]}),
    ];
    mounts.extend(s.mounts.iter().map(bind));
    let mut config = json!({
        "ociVersion": "1.0.2",
        "process": {
            "terminal": false,
            "user": {"uid": s.uid, "gid": s.uid},
            "args": [PYTHON, "-I", "-B", "-u", "-c", BOOTSTRAP, s.limits.output_bytes.to_string()],
            "env": ENV,
            "cwd": "/workspace",
            "noNewPrivileges": true,
            "capabilities": {"bounding": [], "effective": [], "inheritable": [], "permitted": [], "ambient": []},
            "rlimits": [
                {"type": "RLIMIT_NOFILE", "hard": 1024, "soft": 1024},
                {"type": "RLIMIT_CORE", "hard": 0, "soft": 0},
                {"type": "RLIMIT_AS", "hard": s.limits.memory_bytes, "soft": s.limits.memory_bytes},
                {"type": "RLIMIT_NPROC", "hard": s.limits.processes, "soft": s.limits.processes},
                {"type": "RLIMIT_CPU", "hard": 300, "soft": 300},
                {"type": "RLIMIT_FSIZE", "hard": 268_435_456, "soft": 268_435_456},
            ],
        },
        "root": {"path": s.rootfs, "readonly": true},
        "hostname": "sandbox",
        "mounts": mounts,
        "linux": {
            "namespaces": NAMESPACES.iter().map(|ns| json!({"type": ns})).collect::<Vec<_>>(),
            "resources": {
                "memory": {"limit": s.limits.memory_bytes, "swap": s.limits.memory_bytes},
                "pids": {"limit": s.limits.host_tasks()},
                "cpu": {"quota": s.limits.cpu_millis * 100, "period": 100_000},
            },
            "maskedPaths": ["/proc/kcore", "/proc/keys", "/proc/sched_debug", "/proc/timer_list"],
            "readonlyPaths": ["/proc/bus", "/proc/fs", "/proc/irq", "/proc/sys", "/proc/sysrq-trigger"],
        },
    });
    if let Some(path) = s.cgroup_path {
        config["linux"]["cgroupsPath"] = json!(path);
    }
    config
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn good() -> Value {
        oci_config(&Sandbox {
            rootfs: Path::new("/srv/rootfs"),
            mounts: &[
                Bind {
                    source: "/state/stage0".into(),
                    target: "/workspace".into(),
                    read_only: false,
                },
                Bind {
                    source: "/state/stage1".into(),
                    target: "/inputs/sales".into(),
                    read_only: true,
                },
            ],
            uid: SANDBOX_UID,
            limits: Limits::default(),
            cgroup_path: Some(Path::new("/loamz/session")),
        })
    }

    #[test]
    fn config_has_every_limit_and_no_network() {
        let c = good();
        assert_eq!(c["linux"]["resources"]["memory"]["limit"], 1u64 << 30);
        assert!(Limits::default().valid());
        let small = Limits {
            memory_bytes: 512 << 20,
            ..Limits::default()
        };
        assert!(!small.valid(), "64 processes do not fit in 512 MiB");
        assert_eq!(c["linux"]["resources"]["pids"]["limit"], 768);
        assert_eq!(c["root"]["readonly"], true);
        assert_eq!(c["process"]["noNewPrivileges"], true);
        assert_eq!(c["linux"]["namespaces"][1], json!({"type": "network"}));
        assert_eq!(c["process"]["env"], json!(ENV));
    }

    #[test]
    fn inputs_are_read_only_and_workspace_is_the_one_writable_folder() {
        let c = good();
        assert!(
            c["mounts"][2]["options"]
                .as_array()
                .unwrap()
                .contains(&json!("rw"))
        );
        assert!(
            c["mounts"][2]["options"]
                .as_array()
                .unwrap()
                .contains(&json!("noexec"))
        );
        assert!(
            c["mounts"][3]["options"]
                .as_array()
                .unwrap()
                .contains(&json!("ro"))
        );
    }
}
