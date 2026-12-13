//! Host resource limits. Check the live controllers and process membership before accepting work.

use crate::spec::Limits;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const CGROUP_ROOT: &str = "/sys/fs/cgroup";

pub(super) async fn verify_limits(path: &Path, pid_path: &Path, limits: Limits) -> bool {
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
pub(super) fn report_limits_hit(path: &Path) {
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

pub(super) fn limits_active(group: &Path, pid_path: &Path, limits: Limits) -> bool {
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
