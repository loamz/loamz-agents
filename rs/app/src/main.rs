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

impl ServeSettings {
    async fn serve(&self) -> Result<(), startup::StartError> {
        let sign_in = self.server.discovery_url()?;
        let add_ons = self.add_ons.registry(sign_in)?;
        startup::serve(&self.server, &add_ons).await
    }
}

fn exit_status<T>(result: Result<(), T>) -> ExitCode
where
    T: std::fmt::Display,
{
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("loamz-agents: {error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    start_logging();
    match cli.command {
        Command::Openapi => exit_status(openapi::yaml().map(|document| print!("{document}"))),
        Command::Serve(settings) => exit_status(settings.serve().await),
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
