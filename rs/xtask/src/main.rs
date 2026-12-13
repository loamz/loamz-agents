//! Build tools of this repository: `cargo xtask check-deps` and `cargo xtask notices`.

mod cargo;
mod check_deps;
mod notices;

use std::{env, process::ExitCode};

const USAGE: &str = "usage: cargo xtask <task>

  check-deps   fails when a direct dependency has no entry in DEPENDENCIES.toml
  notices      prints the licences of every library compiled into the server";

fn main() -> ExitCode {
    let tasks: Vec<String> = env::args().skip(1).collect();
    let tasks: Vec<&str> = tasks.iter().map(String::as_str).collect();

    let done = match tasks[..] {
        ["check-deps"] => check_deps::run(),
        ["notices"] => notices::run(),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}
