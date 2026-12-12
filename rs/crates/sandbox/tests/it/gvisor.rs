#![allow(clippy::unwrap_used)]

use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    time::{Duration, Instant},
};

use loamz_sandbox::{
    CodeRunner, Error, ExecRequest, ExecResult, FileChange, HttpCodeRunner, Mount, OpenSession,
    api::{self, Token},
    service::{Config, Limits, Platform, Service},
};

const BEARER: &str = "real-gvisor-integration-bearer-token";
const TOKEN_CANARY: &str = "LOAMZ_SANDBOX_TEST_ENV_CANARY";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = env::temp_dir().join(format!("loamz-gvisor-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn run(client: &impl CodeRunner, id: &str, code: &str) -> ExecResult {
    let result = client
        .exec(
            id,
            ExecRequest {
                code: code.into(),
                timeout_ms: 5000,
            },
        )
        .await
        .unwrap();
    assert!(result.ok, "sandbox program failed: {}", result.stderr);
    result
}

fn session(id: &str, mounts: Vec<Mount>) -> OpenSession {
    OpenSession {
        id: id.into(),
        mounts,
    }
}

fn fixture(scratch: &Scratch) -> Config {
    let path = |name: &str| scratch.0.join(name);
    for dir in ["data", "data/work", "data/input", "outside"] {
        fs::create_dir(path(dir)).unwrap();
    }
    for dir in ["data/work", "data/input"] {
        fs::set_permissions(path(dir), fs::Permissions::from_mode(0o777)).unwrap();
    }
    fs::write(path("outside/do-not-read"), "host private").unwrap();
    fs::write(path("data/input/read.txt"), "input data").unwrap();
    symlink(path("outside"), path("data/link")).unwrap();
    let production = env::var("LOAMZ_TEST_CGROUPS").as_deref() == Ok("true");
    Config {
        runsc: env::var_os("LOAMZ_RUNSC").map(PathBuf::from).unwrap(),
        rootfs: env::var_os("LOAMZ_ROOTFS").map(PathBuf::from).unwrap(),
        data_root: path("data"),
        state_dir: path("state"),
        platform: if env::var("LOAMZ_PLATFORM").as_deref() == Ok("systrap") {
            Platform::Systrap
        } else {
            Platform::Ptrace
        },
        development: !production,
        uid: 65534,
        cgroup_parent: env::var_os("LOAMZ_SANDBOX_CGROUP_PARENT").map(PathBuf::from),
        limits: Limits {
            output_bytes: 4096,
            ..Limits::default()
        },
        max_sessions: 2,
        idle: Duration::from_secs(2),
    }
}

fn configured() -> bool {
    match (env::var_os("LOAMZ_RUNSC"), env::var_os("LOAMZ_ROOTFS")) {
        (None, None) => {
            eprintln!("Real gVisor skipped: set LOAMZ_RUNSC and LOAMZ_ROOTFS");
            false
        }
        (Some(_), Some(_)) => true,
        _ => panic!("set both LOAMZ_RUNSC and LOAMZ_ROOTFS"),
    }
}

#[tokio::test]
async fn http_sessions_reuse_python_and_keep_host_access_narrow() {
    if !configured() {
        return;
    }
    let scratch = Scratch::new();
    let config = fixture(&scratch);
    let (service, client, server) = serve(&scratch, config).await;
    let mount = |target: &str, source: &str, read_only| Mount {
        target: target.into(),
        source: source.into(),
        read_only,
    };

    check_invalid_mounts(&client, mount).await;

    let mounts = vec![
        mount("/workspace", "work", false),
        mount("/inputs/ro", "input", true),
    ];
    let opening = Instant::now();
    client.open(session("main", mounts.clone())).await.unwrap();
    let startup = opening.elapsed();
    client
        .open(session("main", mounts.into_iter().rev().collect()))
        .await
        .unwrap();
    assert_eq!(
        client.open(session("main", vec![])).await.unwrap_err(),
        Error::Conflict
    );

    let data = scratch.0.join("data");
    fs::rename(data.join("work"), data.join("original")).unwrap();
    fs::create_dir(data.join("work")).unwrap();
    let result = run(
        &client,
        "main",
        "x = 41\nopen('/workspace/output.txt', 'w').write('hello')",
    )
    .await;
    assert_eq!(
        result.files,
        [FileChange {
            path: "output.txt".into(),
            size: 5
        }]
    );
    assert_eq!(
        fs::read_to_string(data.join("original/output.txt")).unwrap(),
        "hello"
    );
    assert!(!data.join("work/output.txt").exists());

    let start = Instant::now();
    let result = run(&client, "main", "print(x + 1)").await;
    let warm = start.elapsed();
    assert_eq!(result.stdout.trim(), "42");
    assert!(result.files.is_empty());
    eprintln!("real gVisor session open {startup:?}, warm call {warm:?}");

    check_isolation(&client, &scratch).await;
    check_python_packages(&client).await;

    client
        .open(session(
            "readonly",
            vec![mount("/workspace", "input", true)],
        ))
        .await
        .unwrap();
    let separate = run(&client, "readonly", "import errno\nassert 'x' not in globals()\ntry:\n open('forbidden', 'w')\nexcept OSError as e:\n assert e.errno == errno.EROFS\nelse:\n raise AssertionError('writable')").await;
    assert!(separate.files.is_empty());
    assert_eq!(
        client.open(session("third", vec![])).await.unwrap_err(),
        Error::AtCapacity
    );
    client.close("readonly").await.unwrap();

    let memory = run(&client, "main", "try:\n bytearray(1536 << 20)\nexcept MemoryError:\n print('memory bounded')\nelse:\n raise AssertionError('unbounded allocation')").await;
    assert_eq!(memory.stdout.trim(), "memory bounded");
    check_process_budget(&client).await;

    check_lifecycle(&client).await;
    service.shutdown().await;
    server.abort();
    assert!(
        !fs::read_dir(scratch.0.join("state"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("session-"))
    );
}

async fn check_python_packages(client: &HttpCodeRunner) {
    let code = r"
from io import BytesIO
from resource import RLIMIT_AS, getrlimit

assert getrlimit(RLIMIT_AS) == (1 << 30, 1 << 30)

import numpy as np
assert (np.arange(6).reshape(2, 3) @ np.ones(3)).tolist() == [3, 12]

import pandas as pd
assert pd.DataFrame({'team': ['a', 'b', 'a'], 'value': [2, 4, 3]}).groupby('team')['value'].sum().to_dict() == {'a': 5, 'b': 4}

import matplotlib.pyplot as plt
figure, axes = plt.subplots()
axes.plot([1, 2], [3, 4])
png = BytesIO()
figure.savefig(png, format='png')
plt.close(figure)
assert png.getvalue().startswith(b'\x89PNG\r\n\x1a\n')

from openpyxl import Workbook, load_workbook
sheet = BytesIO()
book = Workbook()
book.active.append(['total', 9])
book.save(sheet)
sheet.seek(0)
loaded = load_workbook(sheet, read_only=True)
assert list(loaded.active.values) == [('total', 9)]
loaded.close()
print('numpy, pandas, matplotlib and openpyxl passed under the memory limit')
";
    // This first use includes native extension loading and Matplotlib's font scan.
    let result = client
        .exec(
            "main",
            ExecRequest {
                code: code.into(),
                timeout_ms: 30_000,
            },
        )
        .await
        .unwrap_or_else(|error| panic!("sandbox package check did not complete: {error:?}"));
    assert!(result.ok, "sandbox package check failed: {}", result.stderr);
    assert_eq!(
        result.stdout.trim(),
        "numpy, pandas, matplotlib and openpyxl passed under the memory limit"
    );
    eprintln!("{}", result.stdout.trim());
}

async fn serve(
    scratch: &Scratch,
    config: Config,
) -> (Service, HttpCodeRunner, tokio::task::JoinHandle<()>) {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
    let token_path = scratch.0.join("token");
    fs::write(&token_path, format!("{BEARER}\n")).unwrap();
    let service = Service::new(config).await.unwrap();
    let token = Token::from_file(&token_path).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = api::router(service.clone(), &token);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = HttpCodeRunner::new(&base, &token_path).unwrap();
    check_http(&base).await;

    (service, client, server)
}

async fn check_invalid_mounts(client: &HttpCodeRunner, mount: impl Fn(&str, &str, bool) -> Mount) {
    for source in ["../outside", "/etc", "link"] {
        assert_eq!(
            client
                .open(session("bad", vec![mount("/workspace", source, false)]))
                .await
                .unwrap_err(),
            Error::Invalid
        );
    }
    assert_eq!(
        client
            .open(session("bad", vec![mount("/proc", "work", false)]))
            .await
            .unwrap_err(),
        Error::Invalid
    );
}

async fn check_http(base: &str) {
    let raw = reqwest::Client::new();
    assert_eq!(
        raw.get(format!("{base}/healthz"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        raw.get(format!("{base}/healthz"))
            .bearer_auth(BEARER)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let invalid = raw
        .post(format!("{base}/v1/sessions"))
        .bearer_auth(BEARER)
        .header("content-type", "application/json")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), 400);
    assert_eq!(
        invalid.headers()["content-type"],
        "application/problem+json"
    );
    let huge = raw
        .post(format!("{base}/v1/sessions"))
        .bearer_auth(BEARER)
        .header("content-type", "application/json")
        .body(" ".repeat((2 << 20) + 1))
        .send()
        .await
        .unwrap();
    assert_eq!(huge.status(), 413);
}

async fn check_isolation(client: &HttpCodeRunner, scratch: &Scratch) {
    let verify = format!(
        r"
import errno, os, socket
assert open('/inputs/ro/read.txt').read() == 'input data'
# The mount is refused as read-only. The root is too, but in production the guest is not its owner and is refused for that first.
for path, refusals in (('/inputs/ro/write.txt', (errno.EROFS,)), ('/read-only.txt', (errno.EROFS, errno.EACCES))):
    try:
        open(path, 'w').close()
    except OSError as error:
        assert error.errno in refusals, error
    else:
        raise AssertionError(path)
assert {canary:?} not in os.environ
assert not os.path.exists({outside:?})
assert all(n == 'lo' for _, n in socket.if_nameindex())
try:
    socket.create_connection(('192.0.2.1', 80), timeout=0.2)
except OSError:
    pass
else:
    raise AssertionError('network connection succeeded')
with open('/tmp/capped', 'wb') as f:
    block = b'x' * (1 << 20)
    try:
        for i in range(65):
            f.write(block)
    except OSError as error:
        assert error.errno == errno.ENOSPC, error
    else:
        raise AssertionError('temporary filesystem exceeds 64 MiB')
os.unlink('/tmp/capped')
",
        canary = TOKEN_CANARY,
        outside = scratch.0.join("outside/do-not-read").display().to_string()
    );
    run(client, "main", &verify).await;
    let background = r"
import threading, time
def later():
    time.sleep(0.4)
    open('background.txt', 'w').write('resumed')
threading.Thread(target=later, daemon=True).start()
";
    run(client, "main", background).await;
    let path = scratch.0.join("data/original/background.txt");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!path.exists(), "guest ran while paused");
    run(client, "main", "time.sleep(0.5)").await;
    assert_eq!(fs::read_to_string(path).unwrap(), "resumed");

    let output = run(
        client,
        "main",
        "import os\nos.write(1, b'x' * 20000)\nos.write(2, b'e' * 20000)",
    )
    .await;
    assert!(output.truncated);
    assert_eq!(output.stdout.len(), 2048);
    assert_eq!(output.stderr.len(), 2048);
}

async fn check_lifecycle(client: &HttpCodeRunner) {
    let wait = || ExecRequest {
        code: "import time; time.sleep(1.5)".into(),
        timeout_ms: 10_000,
    };
    let (first, second) = tokio::join!(client.exec("main", wait()), client.exec("main", wait()));
    assert!(matches!(
        (first, second),
        (Ok(_), Err(Error::Conflict)) | (Err(Error::Conflict), Ok(_))
    ));

    let problem = client
        .exec(
            "main",
            ExecRequest {
                code: "while True: pass".into(),
                timeout_ms: 200,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(problem, Error::Timeout);
    assert_eq!(
        client
            .exec(
                "main",
                ExecRequest {
                    code: String::new(),
                    timeout_ms: 100
                }
            )
            .await
            .unwrap_err(),
        Error::Gone
    );
    client.close("main").await.unwrap();

    client.open(session("crash", vec![])).await.unwrap();
    assert_eq!(
        client
            .exec(
                "crash",
                ExecRequest {
                    code: "import os; os._exit(17)".into(),
                    timeout_ms: 2000
                }
            )
            .await
            .unwrap_err(),
        Error::Gone
    );
    assert_eq!(
        client
            .exec(
                "crash",
                ExecRequest {
                    code: String::new(),
                    timeout_ms: 100
                }
            )
            .await
            .unwrap_err(),
        Error::Gone
    );
    client.close("crash").await.unwrap();

    client.open(session("idle", vec![])).await.unwrap();
    tokio::time::sleep(Duration::from_millis(4200)).await;
    assert_eq!(
        client
            .exec(
                "idle",
                ExecRequest {
                    code: String::new(),
                    timeout_ms: 100
                }
            )
            .await
            .unwrap_err(),
        Error::NotFound
    );
}

async fn check_process_budget(client: &HttpCodeRunner) {
    // Ordinary parallel work fits; more is refused to the code itself, and the session goes on.
    client.open(session("pids", vec![])).await.unwrap();
    let probe = r"
import os, signal, time
def fork(wanted):
    children = []
    try:
        for _ in range(wanted):
            try:
                pid = os.fork()
            except OSError:
                break
            if pid == 0:
                time.sleep(30)
                os._exit(0)
            children.append(pid)
        return len(children)
    finally:
        for pid in children:
            os.kill(pid, signal.SIGKILL)
        for pid in children:
            os.waitpid(pid, 0)
assert fork(24) == 24, 'ordinary parallel work must fit'
reached = fork(144)
assert 24 < reached < 64, reached
";
    for (code, step) in [(probe, "fork probe"), ("print(1)", "the call after it")] {
        let request = ExecRequest {
            code: code.into(),
            timeout_ms: 60_000,
        };
        let reply = client.exec("pids", request).await;
        let reply = reply.unwrap_or_else(|error| {
            panic!("{step}: the sandbox died ({error}); the service's log above says which host limit it hit")
        });
        assert!(reply.ok, "{step}: {}", reply.stderr);
    }
    client.close("pids").await.unwrap();
}

/// Feed the Q13 export from the NYC taxi benchmark to the real offline interpreter.
#[tokio::test]
#[ignore = "requires real gVisor, a PyArrow rootfs and LOAMZ_TEST_TAXI_ARROW"]
async fn fits_taxi_fares_from_a_read_only_workspace() {
    assert!(configured());
    let arrow = env::var_os("LOAMZ_TEST_TAXI_ARROW").unwrap();
    let scratch = Scratch::new();
    let config = fixture(&scratch);
    let file = scratch.0.join("data/input/taxi.arrow");
    fs::copy(arrow, &file).unwrap();
    assert!(fs::metadata(file).unwrap().len() <= 24_576 - 512);
    let (service, client, server) = serve(&scratch, config).await;
    client
        .open(session(
            "taxi-fit",
            vec![Mount {
                source: "input".into(),
                target: "/workspace".into(),
                read_only: true,
            }],
        ))
        .await
        .unwrap();
    let output = run(
        &client,
        "taxi-fit",
        r"
import os
import numpy as np
import pyarrow.ipc as ipc
t = ipc.open_stream('/workspace/taxi.arrow').read_all()
assert t.column_names == ['distance', 'fare'] and t.num_rows == 1000
distance, fare = t['distance'].to_numpy(), t['fare'].to_numpy()
slope, intercept = np.polyfit(distance, fare, 1)
assert abs(slope - 3.79315) < 0.00001
assert abs(intercept - 6.22618) < 0.00001
assert not any('TOKEN' in name or 'SECRET' in name for name in os.environ)
print('taxi fit passed')
",
    )
    .await;
    assert_eq!(output.stdout.trim(), "taxi fit passed");
    client.close("taxi-fit").await.unwrap();
    service.shutdown().await;
    server.abort();
}
