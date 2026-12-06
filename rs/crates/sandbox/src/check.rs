//! The runner's second check, adapted from Loamz Data (check.rs). Fail closed on lost OCI isolation.

use serde_json::{Value, json};

use crate::spec::{BIND_OPTIONS, BOOTSTRAP, CAPABILITIES, ENV, NAMESPACES, PYTHON, TMP_BYTES};

pub fn verify(config: &Value, uid: u32, limited: bool) -> bool {
    let process = &config["process"];
    let linux = &config["linux"];
    let positive = |value: &Value| value.as_u64().is_some_and(|value| value > 0);
    let resources = &linux["resources"];
    config["root"]["readonly"] == true
        && process["noNewPrivileges"] == true
        && process["user"] == json!({"uid": uid, "gid": uid})
        && process["env"] == json!(ENV)
        && process["cwd"] == "/workspace"
        && process["terminal"] == false
        && process["args"].as_array().is_some_and(|args| {
            args.len() == 7
                && args[..6] == [PYTHON, "-I", "-B", "-u", "-c", BOOTSTRAP].map(Value::from)
        })
        && config.get("hooks").is_none()
        && config.get("annotations").is_none()
        && rlimits(process, resources)
        && CAPABILITIES
            .iter()
            .all(|key| process["capabilities"][key] == json!([]))
        && linux["namespaces"]
            == json!(
                NAMESPACES
                    .iter()
                    .map(|ns| json!({"type": ns}))
                    .collect::<Vec<_>>()
            )
        && (!limited
            || linux["cgroupsPath"]
                .as_str()
                .is_some_and(|path| path.starts_with('/')))
        && positive(&resources["memory"]["limit"])
        && resources["memory"]["swap"] == resources["memory"]["limit"]
        && positive(&resources["pids"]["limit"])
        && positive(&resources["cpu"]["quota"])
        && positive(&resources["cpu"]["period"])
        && good_mounts(&config["mounts"])
}

fn rlimits(process: &Value, resources: &Value) -> bool {
    let Some(limits) = process["rlimits"].as_array() else {
        return false;
    };
    let get = |name: &str, expected: &Value| {
        limits.iter().any(|value| {
            value["type"] == name && value["hard"] == *expected && value["soft"] == *expected
        })
    };
    // The guest's own process limit must be there and below the host's backstop.
    let guest_processes = limits.iter().find(|value| value["type"] == "RLIMIT_NPROC");
    guest_processes.is_some_and(|value| {
        value["hard"] == value["soft"]
            && value["hard"].as_u64().is_some_and(|n| {
                n > 0
                    && resources["pids"]["limit"]
                        .as_u64()
                        .is_some_and(|host| n < host)
            })
    }) && get("RLIMIT_AS", &resources["memory"]["limit"])
        && get("RLIMIT_CPU", &json!(300))
        && get("RLIMIT_FSIZE", &json!(268_435_456))
        && get("RLIMIT_CORE", &json!(0))
}

fn good_mounts(value: &Value) -> bool {
    let Some(mounts) = value.as_array() else {
        return false;
    };
    let has = |m: &Value, flag: &str| {
        m["options"]
            .as_array()
            .is_some_and(|xs| xs.iter().any(|x| x == flag))
    };
    let mut workspace = 0;
    let mut proc = 0;
    let mut tmp = 0;
    for m in mounts {
        let Some(target) = m["destination"].as_str() else {
            return false;
        };
        let valid = match target {
            "/proc" => {
                proc += 1;
                m["type"] == "proc" && m["source"] == "proc"
            }
            "/tmp" => {
                tmp += 1;
                m["type"] == "tmpfs"
                    && m["source"] == "tmpfs"
                    && has(m, &format!("size={TMP_BYTES}"))
            }
            "/workspace" => {
                workspace += 1;
                m["type"] == "bind" && BIND_OPTIONS.iter().all(|flag| has(m, flag))
            }
            target => {
                target
                    .strip_prefix("/inputs/")
                    .is_some_and(crate::model::plain_id)
                    && m["type"] == "bind"
                    && BIND_OPTIONS.iter().all(|flag| has(m, flag))
                    && has(m, "ro")
                    && !has(m, "rw")
            }
        };
        if !valid
            || !["nosuid", "nodev", "noexec"]
                .iter()
                .all(|flag| has(m, flag))
        {
            return false;
        }
    }
    workspace == 1 && proc == 1 && tmp == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{SANDBOX_UID, tests::good};

    #[test]
    fn what_the_builder_makes_passes() {
        assert!(verify(&good(), SANDBOX_UID, true));
    }

    #[test]
    fn each_lost_promise_is_caught() {
        for (path, bad) in [
            ("/linux/resources/memory/limit", json!(0)),
            ("/linux/resources/pids/limit", json!(0)),
            ("/linux/resources/pids/limit", json!(8)),
            ("/linux/resources/cpu/quota", json!(0)),
            ("/linux/cgroupsPath", Value::Null),
            ("/root/readonly", json!(false)),
            ("/process/user/uid", json!(0)),
            ("/process/capabilities/bounding", json!(["CAP_SYS_ADMIN"])),
            ("/process/env", json!(["SERVICE_TOKEN=secret"])),
            (
                "/linux/namespaces/1",
                json!({"type": "network", "path": "/proc/1/ns/net"}),
            ),
            ("/mounts/1/options", json!(["size=0"])),
            (
                "/mounts/3/options",
                json!(["bind", "rw", "nosuid", "nodev", "noexec"]),
            ),
        ] {
            let mut c = good();
            if let Some(value) = c.pointer_mut(path) {
                *value = bad;
                assert!(!verify(&c, SANDBOX_UID, true), "{path}");
            } else {
                panic!("missing test path {path}");
            }
        }
    }
}
