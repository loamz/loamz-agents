use std::process::ExitCode;

use clap::Parser as _;
use loamz_agents_server::{
    openapi,
    settings::{Cli, Command},
    startup,
};
use tracing_subscriber::{
    EnvFilter, Layer as _, filter::filter_fn, layer::SubscriberExt as _,
    util::SubscriberInitExt as _,
};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    // The SDK's own diagnostics can contain remote-provided text. Keep the filter
    // independent of RUST_LOG so that an operator can safely debug other modules.
    let output = tracing_subscriber::fmt::layer()
        .with_filter(filter_fn(|meta| !meta.target().starts_with("rmcp")));
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(output)
        .init();
    let done = match cli.command {
        Command::Openapi => openapi::yaml()
            .map(|text| print!("{text}"))
            .map_err(|e| e.to_string()),
        Command::Serve(settings) => startup::serve(&settings).await.map_err(|e| e.to_string()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("loamz-agents: {e}");
            ExitCode::FAILURE
        }
    }
}
