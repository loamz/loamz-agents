use std::{process::ExitCode, sync::Arc, time::Duration};

use loamz_agents_kernel::Limits;
use loamz_agents_knowledge::{DocumentReader, PlainText, Readers};
use loamz_agents_providers::{HttpReader, OpenAi, OpenAiEmbedder, OpenAiVoice, VoiceModels};
use loamz_agents_server::{
    auth::Verifier,
    code::Code,
    console,
    data::{Data, Exchange},
    files::{Files, LocalFiles},
    knowledge::KnowledgeApi,
    member::Membership,
    router,
    state::{App, Local},
    web::{Exa, Web},
};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Bus, Connections, Db, Directory, Eraser, Feed, Identities, Imports,
    Knowledge, Skills, Threads, Workflows,
};
use loamz_sandbox::HttpCodeRunner;
use tracing_subscriber::{
    EnvFilter, Layer as _, filter::filter_fn, layer::SubscriberExt as _,
    util::SubscriberInitExt as _,
};

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// A setting that is a secret: `NAME`, or the contents of the file `NAME_FILE` points at (a mounted secret, which does not show in
/// the process's environment or in `docker inspect`).
fn secret(name: &str) -> Result<Option<String>, String> {
    if let Some(value) = setting(name) {
        return Ok(Some(value));
    }
    let Some(file) = setting(&format!("{name}_FILE")) else {
        return Ok(None);
    };
    let value = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("{file} is empty"));
    }
    Ok(Some(value.to_owned()))
}

#[tokio::main]
async fn main() -> ExitCode {
    // The SDK's own diagnostics can contain remote-provided text. Keep the filter
    // independent of RUST_LOG so that an operator can safely debug other modules.
    let output = tracing_subscriber::fmt::layer()
        .with_filter(filter_fn(|meta| !meta.target().starts_with("rmcp")));
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(output)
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

/// Embeddings: `OpenAI`'s, or, with `LOAMZ_AGENTS_EMBEDDING_BASE_URL`, a local server that speaks `/v1/embeddings` (for example
/// text-embeddings-inference). Vectors of different models are never compared, so changing it means indexing again.
fn embedder(base: &str, key: &str) -> Result<OpenAiEmbedder, String> {
    let model =
        setting("LOAMZ_AGENTS_EMBEDDING_MODEL").unwrap_or_else(|| "text-embedding-3-small".into());
    let base = setting("LOAMZ_AGENTS_EMBEDDING_BASE_URL").unwrap_or_else(|| base.to_owned());
    let key = secret("LOAMZ_AGENTS_EMBEDDING_API_KEY")?.unwrap_or_else(|| key.to_owned());
    Ok(OpenAiEmbedder::new(&base, key, &model))
}

/// Speech: `OpenAI`'s, or, with `LOAMZ_AGENTS_VOICE_BASE_URL`, a local server for transcription and speech (live keys stay `OpenAI`'s).
fn voice(base: &str, key: &str, models: VoiceModels) -> Result<OpenAiVoice, String> {
    let voice = OpenAiVoice::new(base, key.to_owned(), models);
    Ok(match setting("LOAMZ_AGENTS_VOICE_BASE_URL") {
        Some(local) => voice.speech_at(
            &local,
            secret("LOAMZ_AGENTS_VOICE_API_KEY")?.unwrap_or_else(|| key.to_owned()),
        ),
        None => voice,
    })
}

/// Loamz Data, when it is configured: `LOAMZ_AGENTS_DATA_URL` and the client this server exchanges a person's token with.
/// The speech models and voices, where the installation names its own.
fn voice_models() -> VoiceModels {
    let mut models = VoiceModels::default();
    for (name, slot) in [
        ("LOAMZ_AGENTS_TRANSCRIBE_MODEL", &mut models.transcribe),
        ("LOAMZ_AGENTS_SPEECH_MODEL", &mut models.speak),
        ("LOAMZ_AGENTS_SPEECH_VOICE", &mut models.voice),
        ("LOAMZ_AGENTS_REALTIME_MODEL", &mut models.realtime),
        ("LOAMZ_AGENTS_REALTIME_VOICE", &mut models.realtime_voice),
    ] {
        if let Some(value) = setting(name) {
            *slot = value;
        }
    }
    models
}

fn data_settings(issuer: &str) -> Result<Option<Arc<Data>>, String> {
    let Some(url) = setting("LOAMZ_AGENTS_DATA_URL") else {
        return Ok(None);
    };
    let audience = setting("LOAMZ_AGENTS_DATA_AUDIENCE").unwrap_or_else(|| "loamz-data".into());
    let client_id =
        setting("LOAMZ_AGENTS_EXCHANGE_CLIENT_ID").unwrap_or_else(|| "loamz-agents".into());
    let secret_file = setting("LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE").ok_or("LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE is not set (the file holding this server's client secret for token exchange)")?;
    let client_secret = std::fs::read_to_string(&secret_file)
        .map_err(|e| format!("{secret_file}: {e}"))?
        .trim()
        .to_owned();
    Ok(Some(Arc::new(Data::new(
        &url,
        &audience,
        Exchange {
            // Keycloak's address for it, as Loamz Data's sign-in is.
            endpoint: format!(
                "{}/protocol/openid-connect/token",
                issuer.trim_end_matches('/')
            ),
            client_id,
            client_secret,
        },
    ))))
}

/// Where files are read from, and the folders on this disk when they are what is read.
type FileSettings = (Option<Arc<dyn Files>>, Option<LocalFiles>);

/// Files: Data's volumes, or folders on this disk when there is no Data and an operator names a place for them.
fn file_settings(data: Option<&Arc<Data>>) -> Result<FileSettings, String> {
    if let Some(data) = data {
        let files: Arc<dyn Files> = data.clone();
        return Ok((Some(files), None));
    }
    let Some(dir) = setting("LOAMZ_AGENTS_FILES_DIR") else {
        return Ok((None, None));
    };
    let quota = setting("LOAMZ_AGENTS_FILES_QUOTA_BYTES")
        .map(|q| {
            q.parse::<u64>()
                .map_err(|_| "LOAMZ_AGENTS_FILES_QUOTA_BYTES is a number of bytes")
        })
        .transpose()?
        .unwrap_or(1024 * 1024 * 1024);
    let local =
        LocalFiles::new(std::path::Path::new(&dir), quota).map_err(|e| format!("{dir}: {e}"))?;
    let files: Arc<dyn Files> = Arc::new(local.clone());
    Ok((Some(files), Some(local)))
}

/// The code interpreter: a sandbox service of its own. Without Data, its data folder must be `LOAMZ_AGENTS_FILES_DIR`, so that a
/// conversation's files are the same for both.
fn code_settings(files: Option<LocalFiles>) -> Result<Option<Arc<Code>>, String> {
    let Some(url) = setting("LOAMZ_AGENTS_SANDBOX_URL") else {
        return Ok(None);
    };
    let token = setting("LOAMZ_AGENTS_SANDBOX_TOKEN_FILE").ok_or(
        "LOAMZ_AGENTS_SANDBOX_TOKEN_FILE is not set (the token the sandbox service reads too)",
    )?;
    let runner = HttpCodeRunner::new(&url, std::path::Path::new(&token))
        .map_err(|e| format!("the sandbox service: {e}"))?;
    Ok(Some(Arc::new(Code::new(Arc::new(runner), files))))
}

fn web_settings() -> Result<Web, String> {
    if setting("LOAMZ_AGENTS_WEB").as_deref() != Some("on") {
        return Ok(Web::default());
    }
    let search = secret("LOAMZ_AGENTS_SEARCH_API_KEY")?
        .as_deref()
        .map(Exa::new)
        .transpose()
        .map_err(|_| "invalid LOAMZ_AGENTS_SEARCH_API_KEY")?
        .map(|adapter| Arc::new(adapter) as Arc<dyn loamz_agents_kernel::web::SearchProvider>);
    let allow_http = setting("LOAMZ_AGENTS_WEB_ALLOW_HTTP").as_deref() == Some("on");
    Ok(Web::enabled(allow_http, search))
}

/// Plain text is read here; everything else by the document reader, when there is one.
fn reader_settings() -> Result<Readers, String> {
    let mut readers: Vec<Arc<dyn DocumentReader>> = vec![Arc::new(PlainText)];
    if let Some(url) = setting("LOAMZ_AGENTS_READER_URL") {
        readers.push(Arc::new(HttpReader::new(
            &url,
            secret("LOAMZ_AGENTS_READER_TOKEN")?,
        )));
    } else {
        tracing::warn!(
            "LOAMZ_AGENTS_READER_URL is not set: knowledge imports read only text and Markdown"
        );
    }
    Ok(Readers(readers))
}

/// The console's settings, and its pages when `LOAMZ_AGENTS_CONSOLE_DIR` holds them.
fn with_console(api: axum::Router, issuer: &str) -> Result<axum::Router, String> {
    let settings = console::Settings {
        authority: issuer.trim_end_matches('/').to_owned(),
        client_id: setting("LOAMZ_AGENTS_CONSOLE_CLIENT_ID")
            .unwrap_or_else(|| "loamz-console".into()),
        frame_origins: setting("LOAMZ_AGENTS_FRAME_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
    };
    let folder = setting("LOAMZ_AGENTS_CONSOLE_DIR");
    console::mount(api, settings, folder.as_deref().map(std::path::Path::new))
}

/// The provider may still be starting when this server does: ask for two minutes before giving up.
async fn realm_keys(verifier: &Verifier) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match verifier.refresh().await {
            Ok(()) => return Ok(()),
            Err(error) if tries == 60 => return Err(format!("the realm's keys: {error}")),
            Err(error) => {
                if tries == 0 {
                    tracing::warn!(%error, "waiting for the sign-in provider");
                }
                tries += 1;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

async fn serve() -> Result<(), String> {
    let listen = setting("LOAMZ_AGENTS_LISTEN").unwrap_or_else(|| "127.0.0.1:8001".into());
    let database = secret("LOAMZ_AGENTS_DATABASE_URL")?.ok_or(
        "LOAMZ_AGENTS_DATABASE_URL is not set (sqlite:path?mode=rwc or postgres://..., or _FILE)",
    )?;
    let issuer = setting("LOAMZ_AGENTS_OIDC_ISSUER").ok_or(
        "LOAMZ_AGENTS_OIDC_ISSUER is not set (the OpenID provider, such as a Keycloak realm)",
    )?;
    let audience = setting("LOAMZ_AGENTS_OIDC_AUDIENCE").unwrap_or_else(|| "loamz-agents".into());
    let key = secret("LOAMZ_AGENTS_OPENAI_API_KEY")?
        .ok_or("LOAMZ_AGENTS_OPENAI_API_KEY is not set (or _FILE)")?;
    let model = setting("LOAMZ_AGENTS_MODEL").unwrap_or_else(|| "gpt-5.4-mini".into());
    let base =
        setting("LOAMZ_AGENTS_OPENAI_BASE_URL").unwrap_or_else(|| "https://api.openai.com".into());

    // With Loamz Data, workspaces and members are Data's and agents can read its tables; without it, the server keeps its own.
    // The address this server reaches the sign-in provider at, when it is not the one people use.
    let internal = setting("LOAMZ_AGENTS_OIDC_DISCOVERY_URL").unwrap_or_else(|| issuer.clone());
    let data = data_settings(&internal)?;
    let admins: Vec<String> = setting("LOAMZ_AGENTS_ADMINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if data.is_none() && admins.is_empty() {
        return Err("set LOAMZ_AGENTS_DATA_URL to run with Loamz Data, or LOAMZ_AGENTS_ADMINS (the subjects who may create workspaces) to run without it".into());
    }
    let db = Db::connect(&database).await.map_err(|e| e.to_string())?;
    let verifier = Verifier::new(&issuer, &audience).discovering_at(&internal);
    realm_keys(&verifier).await?;
    let limits = Limits {
        timeout: Duration::from_mins(2),
        ..Limits::default()
    };
    // A run holds back the most it could write: every step at the longest answer.
    let reserve = i64::from(limits.max_output_tokens) * i64::from(limits.max_steps);
    let embedder = embedder(&base, &key)?;
    let local = data.is_none().then(|| Local {
        directory: Directory::new(db.clone()),
        admins,
    });
    let (files, local_files) = file_settings(data.as_ref())?;
    let code = code_settings(local_files.clone())?;
    let membership: Arc<dyn Membership> = match &data {
        Some(data) => data.clone(),
        None => Arc::new(Directory::new(db.clone())),
    };
    let app = Arc::new(App {
        web: web_settings()?,
        skills: Skills::new(db.clone()),
        knowledge: KnowledgeApi {
            reader: Arc::new(reader_settings()?),
            store: Knowledge::new(db.clone()),
            imports: Imports::new(db.clone()),
            importing: Arc::new(tokio::sync::Semaphore::new(2)),
            embedder: Arc::new(embedder),
        },
        mcp: Arc::new(loamz_agents_server::mcp::Mcp::configured(
            Connections::new(db.clone()),
        )?),
        threads: Threads::new(db.clone()).reserving(reserve),
        budgets: Budgets::new(db.clone()),
        bus: Bus::new(db.clone()),
        eraser: Eraser::new(db.clone()),
        feed: Feed::new(db.clone()),
        identities: Identities::new(db.clone()),
        installs: loamz_agents_stores::Installs::new(db.clone()),
        agents: Agents::new(db.clone()),
        audit: Audit::new(db.clone()),
        workflows: Workflows::new(db),
        slots: Arc::new(tokio::sync::Semaphore::new(8)),
        membership,
        local,
        data,
        files,
        local_files,
        code,
        voice: Arc::new(voice(&base, &key, voice_models())?),
        model: Arc::new(OpenAi::new(&base, key, &model)),
        verifier,
        limits,
        wake: tokio::sync::broadcast::channel(256).0,
    });
    loamz_agents_server::engine::spawn(app.clone(), Duration::from_millis(500));
    loamz_agents_server::events::spawn(app.clone(), Duration::from_secs(10));
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!(%listen, "loamz-agents is ready");
    axum::serve(listener, with_console(router(app), &issuer)?)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
