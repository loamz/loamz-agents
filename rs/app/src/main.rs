//! The `loamz-agents` program.

mod add_ons;

use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use loamz_agents_server::{openapi, settings::Settings, startup};
use tracing_subscriber::{
    EnvFilter, Layer as _, filter::filter_fn, layer::SubscriberExt as _,
    util::SubscriberInitExt as _,
};

use add_ons::AddOnSettings;

#[derive(Parser)]
#[command(name = "loamz-agents", version, about = "The Loamz Agents server")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server.
    Serve(Box<ServeSettings>),
    /// Print the API's `OpenAPI` document as YAML.
    Openapi,
}

#[derive(Args)]
struct ServeSettings {
    #[command(flatten)]
    server: Settings,
    #[command(flatten)]
    add_ons: AddOnSettings,
}

/// The MCP library's own lines can repeat what a remote server sent, so they are left out whatever `RUST_LOG` says.
fn start_logging() {
    let without_mcp_library = filter_fn(|line| !line.target().starts_with("rmcp"));
    let lines = tracing_subscriber::fmt::layer().with_filter(without_mcp_library);
    let level = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::registry()
        .with(level)
        .with(lines)
        .init();
}

async fn serve(settings: &ServeSettings) -> Result<(), startup::StartError> {
    let sign_in = settings.server.discovery_url()?;
    let add_ons = settings.add_ons.registry(sign_in)?;
    startup::serve(&settings.server, &add_ons).await
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    start_logging();

    let done = match cli.command {
        Command::Openapi => openapi::yaml()
            .map(|text| print!("{text}"))
            .map_err(|e| e.to_string()),
        Command::Serve(settings) => serve(&settings).await.map_err(|e| e.to_string()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("loamz-agents: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::Cli;

    /// Two add-ons whose settings have the same name are only found when the command line is put together.
    #[test]
    fn the_settings_of_all_add_ons_fit_together() {
        Cli::command().debug_assert();
    }
}
