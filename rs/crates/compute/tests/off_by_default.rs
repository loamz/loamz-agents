//! The engine adapters are optional: a build that does not ask for one does not contain it. This asks cargo itself what the default
//! graph holds (not what a file says), and checks the question can see Polars when the feature is asked for.

use std::process::Command;

fn tree(args: &[&str]) -> String {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["tree", "--locked", "--prefix", "none", "--edges", "normal"])
        .args(args)
        .output();
    let out = out.unwrap_or_else(|e| panic!("could not run cargo tree: {e}"));
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn has_polars(tree: &str) -> bool {
    tree.lines()
        .any(|line| line.starts_with("polars ") || line.starts_with("polars-"))
}

#[test]
fn the_default_workspace_build_has_no_polars() {
    assert!(
        !has_polars(&tree(&["--workspace"])),
        "Polars is in the default build"
    );
}

#[test]
fn the_production_build_has_no_polars() {
    let production = tree(&[
        "--workspace",
        "--no-default-features",
        "--features",
        "postgres",
    ]);
    assert!(
        !has_polars(&production),
        "Polars is in the production build"
    );
}

#[test]
fn the_feature_is_what_brings_it_in() {
    assert!(
        has_polars(&tree(&[
            "-p",
            "loamz-agents-compute",
            "--features",
            "polars"
        ])),
        "the polars feature did not bring in Polars"
    );
}
