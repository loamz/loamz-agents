use std::{
    process::ExitCode,
    sync::{Arc, Mutex},
    time::Duration,
};

use loamz_agents_kernel::Limits;
use loamz_agents_providers::OpenAi;
use loamz_agents_server::{auth::Verifier, router, state::App};
use loamz_agents_stores::{Db, Threads};
use tracing_subscriber::EnvFilter;

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match std::env::args().nth(1).as_deref() {
        Some("openapi") => match loamz_agents_server::openapi::yaml() {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("loamz-agents: {e}");
                ExitCode::FAILURE
            }
        },
        Some("serve") => match serve().await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("loamz-agents: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: loamz-agents serve | openapi");
            ExitCode::from(2)
        }
    }
}

async fn serve() -> Result<(), String> {
    let listen = setting("LOAMZ_AGENTS_LISTEN").unwrap_or_else(|| "127.0.0.1:8001".into());
    let database = setting("LOAMZ_AGENTS_DATABASE_URL")
        .ok_or("LOAMZ_AGENTS_DATABASE_URL is not set (sqlite:path?mode=rwc or postgres://...)")?;
    let issuer = setting("LOAMZ_AGENTS_OIDC_ISSUER")
        .ok_or("LOAMZ_AGENTS_OIDC_ISSUER is not set (the Keycloak realm)")?;
    let audience = setting("LOAMZ_AGENTS_OIDC_AUDIENCE").unwrap_or_else(|| "loamz-agents".into());
    let key =
        setting("LOAMZ_AGENTS_OPENAI_API_KEY").ok_or("LOAMZ_AGENTS_OPENAI_API_KEY is not set")?;
    let model = setting("LOAMZ_AGENTS_MODEL").unwrap_or_else(|| "gpt-5.4-mini".into());
    let base =
        setting("LOAMZ_AGENTS_OPENAI_BASE_URL").unwrap_or_else(|| "https://api.openai.com".into());

    let db = Db::connect(&database).await.map_err(|e| e.to_string())?;
    let verifier = Verifier::new(&issuer, &audience);
    verifier
        .refresh()
        .await
        .map_err(|e| format!("the realm's keys: {e}"))?;
    let app = Arc::new(App {
        threads: Threads::new(db),
        model: Arc::new(OpenAi::new(&base, key, &model)),
        verifier,
        limits: Limits {
            timeout: Duration::from_mins(2),
            ..Limits::default()
        },
        running: Mutex::new(std::collections::HashMap::new()),
    });
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!(%listen, "loamz-agents is ready");
    axum::serve(listener, router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
