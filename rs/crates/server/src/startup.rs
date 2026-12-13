//! Starting the server: everything is built from the settings, then served until the process is stopped.

use std::{sync::Arc, time::Duration};

use loamz_agents_kernel::{Limits, TurnLimits};
use loamz_agents_knowledge::{DocumentReader, PlainText, Readers};
use loamz_agents_providers::{HttpReader, OpenAi, OpenAiEmbedder, OpenAiVoice, VoiceModels};
use loamz_agents_runtime::{Lives, Places, Runtime, Timing};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Bus, Connections, Db, DbError, Directory, Eraser, Feed, Identities,
    Imports, Installs, Knowledge, Sessions, Skills, Tasks, Workflows,
};
use loamz_sandbox::HttpCodeRunner;
use tokio::signal::unix::{SignalKind, signal};

use crate::{
    auth::{KeysError, Verifier},
    code::Code,
    console::{self, ConsoleError},
    knowledge::KnowledgeApi,
    mcp::{Mcp, VaultError},
    platform::{
        LoamzData, LocalFiles, Platform, Standalone, Workspaces,
        data::{Data, Exchange},
    },
    router,
    sessions::{self, Peers, SignIns},
    settings::{Settings, SettingsError},
    state::App,
    web::{Exa, Web},
};

/// Why the server could not start, or stopped.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error("the database: {0}")]
    Database(#[from] DbError),
    #[error("the realm's keys: {0}")]
    Keys(#[from] KeysError),
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Console(#[from] ConsoleError),
    #[error("{}: {source}", dir.display())]
    Files {
        dir: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("the sandbox service: {0}")]
    Sandbox(#[from] loamz_sandbox::Error),
    #[error("invalid LOAMZ_AGENTS_SEARCH_API_KEY")]
    SearchKey,
    #[error("{0}")]
    Network(#[from] std::io::Error),
}

/// Embeddings: the provider's, or, with an address of their own, a local server that speaks `/v1/embeddings`.
fn embedder(settings: &Settings, base: &str, key: &str) -> Result<OpenAiEmbedder, SettingsError> {
    let base = settings.embedding_base().unwrap_or(base);
    let key = settings.embedding_key()?.unwrap_or_else(|| key.to_owned());
    Ok(OpenAiEmbedder::new(base, key, settings.embedding_model()))
}

/// Speech: the provider's, or, with an address of their own, a local server for transcription and speech (live keys stay the provider's).
fn voice(settings: &Settings, base: &str, key: &str) -> Result<OpenAiVoice, SettingsError> {
    let names = settings.voice_names();
    let mut models = VoiceModels::default();
    for (value, slot) in [
        (names.transcribe, &mut models.transcribe),
        (names.speech, &mut models.speak),
        (names.speech_voice, &mut models.voice),
        (names.realtime, &mut models.realtime),
        (names.realtime_voice, &mut models.realtime_voice),
    ] {
        if let Some(value) = value {
            value.clone_into(slot);
        }
    }
    let voice = OpenAiVoice::new(base, key.to_owned(), models);
    Ok(match settings.voice_base() {
        Some(local) => voice.speech_at(
            local,
            settings.voice_key()?.unwrap_or_else(|| key.to_owned()),
        ),
        None => voice,
    })
}

/// With Loamz Data when it has an address; otherwise on its own, which needs someone who may create workspaces.
fn platform(
    settings: &Settings,
    db: &Db,
    mcp: &Arc<Mcp>,
    discovery: &str,
) -> Result<Arc<dyn Platform>, StartError> {
    if let Some(url) = settings.data_url() {
        let client = settings.exchange_client()?;
        let data = Data::new(
            url,
            settings.data_audience(),
            Exchange {
                // The provider's address for it, as Loamz Data's sign-in is.
                endpoint: format!(
                    "{}/protocol/openid-connect/token",
                    discovery.trim_end_matches('/')
                ),
                client_id: client.id,
                client_secret: client.secret,
            },
        );
        let identities = Identities::new(db.clone());
        return Ok(Arc::new(LoamzData::new(data, identities, mcp.clone())));
    }
    let workspaces = Workspaces {
        directory: Directory::new(db.clone()),
        admins: settings.admins()?,
    };
    let files = match settings.files_dir() {
        Some(dir) => Some(
            LocalFiles::new(dir, settings.files_quota()?).map_err(|source| StartError::Files {
                dir: dir.to_owned(),
                source,
            })?,
        ),
        None => None,
    };
    Ok(Arc::new(Standalone::new(workspaces, files)))
}

/// The code interpreter: a sandbox service of its own. Without Data, its data folder is the files folder, so that a conversation's
/// files are the same for both.
async fn code(
    settings: &Settings,
    files: Option<LocalFiles>,
) -> Result<Option<Arc<Code>>, StartError> {
    let Some((url, token)) = settings.sandbox()? else {
        return Ok(None);
    };
    let runner = HttpCodeRunner::new(url, token)?;
    let query_files = match &settings.query_files_dir {
        Some(path) => Some(crate::code::QueryFiles::open(path, &runner).await?),
        None => None,
    };
    Ok(Some(Arc::new(
        Code::new(Arc::new(runner), files).with_query_files(query_files),
    )))
}

fn web(settings: &Settings) -> Result<Web, StartError> {
    if !settings.web_on() {
        return Ok(Web::default());
    }
    let search = settings
        .search_key()?
        .as_deref()
        .map(Exa::new)
        .transpose()
        .map_err(|_| StartError::SearchKey)?
        .map(|adapter| Arc::new(adapter) as Arc<dyn loamz_agents_kernel::web::SearchProvider>);
    Ok(Web::enabled(settings.web_allows_http(), search))
}

/// Plain text is read here; everything else by the document reader, when there is one.
fn readers(settings: &Settings) -> Result<Readers, SettingsError> {
    let mut readers: Vec<Arc<dyn DocumentReader>> = vec![Arc::new(PlainText)];
    if let Some(url) = settings.reader_url() {
        readers.push(Arc::new(HttpReader::new(url, settings.reader_token()?)));
    } else {
        tracing::warn!(
            "LOAMZ_AGENTS_READER_URL is not set: knowledge imports read only text and Markdown"
        );
    }
    Ok(Readers(readers))
}

/// The console's settings, and its pages when a folder holds them.
fn with_console(
    api: axum::Router,
    settings: &Settings,
    issuer: &str,
) -> Result<axum::Router, ConsoleError> {
    let console_settings = console::Settings {
        authority: issuer.trim_end_matches('/').to_owned(),
        client_id: settings.console_client_id().to_owned(),
        frame_origins: settings.frame_origins(),
    };
    console::mount(api, console_settings, settings.console_dir())
}

/// The provider may still be starting when this server does: ask for two minutes before giving up.
async fn realm_keys(verifier: &Verifier) -> Result<(), KeysError> {
    let mut tries = 0;
    loop {
        match verifier.refresh().await {
            Ok(()) => return Ok(()),
            Err(error) if tries == 60 => return Err(error),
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

pub async fn serve(settings: &Settings) -> Result<(), StartError> {
    let issuer = settings.issuer()?;
    let discovery = settings.discovery_url()?;
    let key = settings.openai_key()?;
    let base = settings.openai_base();
    let db = Db::connect(&settings.database_url()?).await?;
    let verifier = Verifier::new(issuer, settings.audience()).discovering_at(discovery);
    realm_keys(&verifier).await?;
    let limits = Limits {
        timeout: Duration::from_mins(2),
        ..Limits::default()
    };
    let mcp = Arc::new(Mcp::configured(
        Connections::new(db.clone()),
        settings.mcp_hosts(),
        &settings.openbao(),
    )?);
    let platform = platform(settings, &db, &mcp, discovery)?;
    let tasks = Tasks::new(db.clone()).at(settings.address().to_owned());
    let app = Arc::new(App {
        web: web(settings)?,
        skills: Skills::new(db.clone()),
        knowledge: KnowledgeApi {
            reader: Arc::new(readers(settings)?),
            store: Knowledge::new(db.clone()),
            imports: Imports::new(db.clone()),
            importing: Arc::new(tokio::sync::Semaphore::new(2)),
            embedder: Arc::new(embedder(settings, base, &key)?),
        },
        mcp,
        sessions: Sessions::new(db.clone()),
        runtime: Runtime::new(Arc::new(tasks.clone()), places(settings), Timing::default()),
        tasks,
        lives: Lives::default(),
        sign_ins: SignIns::default(),
        peers: Peers::default(),
        // Python may run for a minute and says itself when that is over.
        turns: TurnLimits {
            tool_timeout: Duration::from_secs(90),
            ..TurnLimits::default()
        },
        budgets: Budgets::new(db.clone()),
        bus: Bus::new(db.clone()),
        eraser: Eraser::new(db.clone()),
        feed: Feed::new(db.clone()),
        identities: Identities::new(db.clone()),
        installs: Installs::new(db.clone()),
        agents: Agents::new(db.clone()),
        audit: Audit::new(db.clone()),
        workflows: Workflows::new(db),
        slots: Arc::new(tokio::sync::Semaphore::new(8)),
        code: code(settings, platform.uploads().cloned()).await?,
        platform,
        voice: Arc::new(voice(settings, base, &key)?),
        model: Arc::new(OpenAi::new(base, key, settings.model())),
        verifier,
        limits,
    });
    sessions::start(&app).await;
    crate::engine::spawn(app.clone(), Duration::from_millis(500));
    crate::events::spawn(app.clone(), Duration::from_secs(10));
    let listen = settings.listen();
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(%listen, "loamz-agents is ready");
    let runtime = app.runtime.clone();
    let closing = runtime.clone();
    let serving = axum::serve(listener, with_console(router(app), settings, issuer)?)
        .with_graceful_shutdown(async move { closing.closing().await });
    // Work comes to a saved step while the last requests are answered; what is not finished goes on at another server, or at the next start.
    let (served, ()) = tokio::join!(serving, async {
        told_to_stop().await;
        tracing::info!("shutting down");
        runtime.close().await;
    });
    Ok(served?)
}

/// Waits for what a person (Ctrl-C) or a supervisor (SIGTERM) says.
async fn told_to_stop() {
    let term = async {
        match signal(SignalKind::terminate()) {
            Ok(mut term) => drop(term.recv().await),
            Err(error) => {
                tracing::warn!(%error, "cannot hear SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = term => {}
    }
}

/// How much runs at once here. Each kind of work has places of its own, so that nobody who chats waits for work in the background.
fn places(settings: &Settings) -> Places {
    let limits = |places, minutes| loamz_agents_runtime::Limits {
        places,
        time: Duration::from_mins(minutes),
    };
    Places::new(
        limits(settings.chat_places(), 5),
        limits(settings.background_places(), 30),
        limits(2, 30),
    )
}
