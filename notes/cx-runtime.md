# Runtime handoff

## Sandbox

The Python 3.12 rootfs installs NumPy 2.5.5, pandas 3.1.1, Matplotlib 3.11.2, openpyxl 3.1.5 and their transitive dependencies from hash-verified wheels. The lock file records its regeneration command. The interpreter starts OpenBLAS with one thread and uses Matplotlib's noninteractive Agg backend with its cache under the guest's bounded `/tmp`.

The real gVisor HTTP test used an exported rootfs built by `rs/crates/sandbox/rootfs/build.sh`. In one Python session it ran matrix multiplication, grouped dataframe data, rendered a PNG and wrote and reread an XLSX. It checked the hard and soft 512 MiB address-space limits and rejected a separate 768 MiB allocation. The full test passed in 12.05 s, with 386 ms to open a session and 64 ms for a warm call. The first cold run timed out with the shared five-second deadline. The package check now has its own 30-second deadline at the same memory cap. This run used rootless gVisor with ptrace. The host did not delegate a writable cgroup, so production cgroup enforcement remains unverified.

## Reader

Reader ships its own extraction models, parsers, worker and llama-server pool. The llama pool and its tests moved from `server/engine`. The legacy Python runtime still uses its copy of the native document engine until that runtime is retired. Reader installs and builds without `server/`, and its image extracted a fixture PDF with the bundled worker.

The standard Reader suite passed 95 tests and skipped six that require optional Paddle packages. Ruff passed. The first run in the restricted command sandbox could not exercise the llama subprocesses over loopback. The Reader suite passed with loopback available.

## Rust workspace

`cargo tree --offline --locked --workspace --target all -i reqwest --depth 0` reports only `reqwest v0.13.5`. The workspace keeps rustls and declares the form feature for the token exchange. Reqwest 0.13 uses the platform certificate verifier. [Reqwest changelog](https://github.com/seanmonstar/reqwest/blob/master/CHANGELOG.md)

The SQLite workspace suite passed with three live-provider tests ignored. Rustfmt, workspace Clippy, the dependency inventory, `cargo deny check` and `cargo audit` passed. The first workspace test run hit a loopback bind restriction and passed on rerun with loopback available.
