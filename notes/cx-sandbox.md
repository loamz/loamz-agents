# Sandbox service handoff

`loamz-sandbox` runs independently of the Agents server and Data. It starts one gVisor container with one Python interpreter per session. It exposes `/v1/sessions` and authenticated `/healthz`. The Rust client implements `CodeRunner`. The generated contract is in [specs/sandbox/v1/openapi.yaml](../specs/sandbox/v1/openapi.yaml).

## Run it

Build with `cd rs && cargo build --locked -p loamz-sandbox`. Use a trusted Linux `runsc` binary and a trusted Python rootfs. Build a rootfs with `rs/crates/sandbox/rootfs/build.sh NEW_ROOTFS_DIRECTORY` from the repository root. The builder exports an official Python image and adds the empty mount folders.

Set these before starting the service:

| Setting | Value |
|---|---|
| `LOAMZ_RUNSC`, `LOAMZ_ROOTFS` | Path to the runtime and to the extracted rootfs |
| `LOAMZ_SANDBOX_DATA` | Existing directory for caller-staged input and output |
| `LOAMZ_SANDBOX_STATE` | Separate private directory owned by the service. Its parent must exist. |
| `LOAMZ_SANDBOX_TOKEN_FILE` | File containing a random bearer token of at least 32 characters, outside the data, rootfs and state directories |
| `LOAMZ_SANDBOX_LISTEN` | Defaults to `127.0.0.1:8091`. Use an internal network with protected transport if crossing hosts. |
| `LOAMZ_PLATFORM` | `systrap` by default. Use `ptrace` on WSL2. |
| `LOAMZ_SANDBOX_CGROUP_PARENT` | Optional absolute path relative to the cgroup v2 mount, default `/`. Select a subtree where the runtime can create child cgroups with CPU, memory and PID controllers. |
| `LOAMZ_SANDBOX_DEVELOPMENT` | Defaults to `false`. `true` enables rootless gVisor with no host cgroup enforcement. Use it only on a development machine. |

Production needs root, Linux bind-mount permission, and writable cgroup v2 with the applicable controllers. Start with `unshare -m --propagation private /path/to/loamz-sandbox` as that account. Startup boots a real guest and verifies the Sentry belongs to a cgroup with the configured caps. Each session repeats the check before it accepts code. For unprivileged development on a host that allows user namespaces, use `LOAMZ_SANDBOX_DEVELOPMENT=true unshare -Ur -m --propagation private /path/to/loamz-sandbox`.

The default budgets are 1 GiB memory (each process costs about 10 MiB under gVisor, so a lower memory limit needs a lower process limit: settings that cannot fit are refused), 64 guest processes and threads (the code gets an ordinary error beyond that; the cgroup's `pids.max` is a backstop of 128 + 10 per process, since gVisor spends about eight host tasks on each), one CPU, 256 KiB output shared equally between stdout and stderr, eight sessions, and ten minutes idle. Override them with `LOAMZ_SANDBOX_MEMORY_BYTES`, `LOAMZ_SANDBOX_PROCESSES` (8 to 256), `LOAMZ_SANDBOX_CPU_MILLIS`, `LOAMZ_SANDBOX_OUTPUT_BYTES`, `LOAMZ_SANDBOX_MAX_SESSIONS` and `LOAMZ_SANDBOX_IDLE_S`. A call takes a 1–120,000 ms deadline. The host pauses the entire guest after each response, including background work, and force-deletes it on a timed-out or broken call. A stopped session returns 410 until it is deleted or expires. A concurrent call or delete returns 409.

The bearer is for a trusted broker. It authorizes choosing source directories and working with any session ID on the service. Stage data in a dedicated tree without host secrets or hard links to other data. Mount sources are relative directories opened using `openat2` and pinned by private bind mounts. Mount targets are `/workspace` and up to eight named read-only directories under `/inputs`. In production, staged folders must be readable or writable as appropriate by UID 65534. If the request omits a workspace mount, the service creates and later removes a private workspace. The rootfs is read-only, `/tmp` is a 64 MiB tmpfs and the guest has no external network. Use filesystem quotas on writable staging or state storage to bound total disk use. The service caps individual file size and bounds the metadata it returns.

## Verification

- `cargo fmt --all --check`, workspace Clippy with `-D warnings`, the Rust dependency inventory, `cargo deny check` and `cargo audit` passed. The workspace SQLite run passed 93 tests with three existing live-service tests ignored.
- The native HTTP gate passed on gVisor `release-20260126.0` with `ptrace`, using both the cached Data rootfs and the independently built standalone Python rootfs. One standalone sample measured **382 ms** to open a session and **78 ms** for a warm call, including the pause and resume. This was a local development-mode sample.
- The HTTP gate covers session state and isolation, idempotence, symlink and path rejection, host-visible writes after a rename, read-only mounts and rootfs, absent host environment and network, bounded tmpfs and output, a denied 768 MiB allocation, concurrent calls, background pause, deadline, crash and idle cleanup.
- Plain Docker 29.9.2 on this WSL2 host failed at the staging bind with `Operation not permitted`. Adding `SYS_ADMIN` and `SYS_PTRACE` with the built-in seccomp profile still failed during gVisor startup. A development startup reached readiness with just `--cap-add=SYS_ADMIN --security-opt seccomp=unconfined` in a disposable, network-disabled Docker container. AppArmor was absent from this daemon's reported security options.
- Automatic approval rejected the production Docker and additional Docker integration runs because those configurations relaxed isolation. Native production startup as an unprivileged user correctly refused to start. The cgroup verification code has unit coverage, but live production CPU, memory and process enforcement are unverified here. The live test includes a bounded fork probe selected with `LOAMZ_TEST_CGROUPS=true` on a suitable host. The lead owns the Agents tool wiring.

## Dependencies and source

`rustix` is backed by the Bytecode Alliance. Considered direct `libc` calls and shelling out to mount utilities. `rustix` provides safe typed Linux system calls and keeps the pinned source in the service process. `subtle` is maintained by the Dalek cryptography project and was already in the lockfile. It provides constant-time comparison of fixed-size bearer digests. Normal string equality has early exits.

The runtime commands and isolation tests adapt Data's `exec.rs`, OCI and policy code adapt `spec.rs` and `check.rs`, path and metadata handling adapt `commit.rs`, and the rootfs export follows `runner/rootfs`. The crate builds and runs independently of the Data checkout.

## Production run (2026-11-29, owner's machine, root, cgroup v2, `ptrace`)

The whole real gVisor test passed with host limits on (`LOAMZ_TEST_CGROUPS=true`): isolation, the numeric packages, the process limit
refusing the code, memory and output bounds, timeouts, crashes and idle cleanup. Earlier runs found two faults that only host limits
showed, both fixed: a dozen processes passed the host's task limit, and 60 processes passed 512 MiB of memory.
