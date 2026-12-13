//! Starting the server: everything is built from the settings and the add-ons it is given, then served until the process is stopped.

use std::{sync::Arc, time::Duration};

use loamz_agents_integration::Registry;
use loamz_agents_kernel::TurnLimits;
use loamz_agents_knowledge::{DocumentReader, PlainText, Readers};
use loamz_agents_providers::{OpenAi, OpenAiEmbedder, OpenAiVoice, VoiceModels};
use loamz_agents_runtime::{Lives, Places, Runtime, Timing};
use loamz_agents_stores::{
    Agents, Approvals, Audit, Budgets, Connections, Db, DbError, Deployments, Directory, Eraser,
    Events, Feed, Imports, Installs, Knowledge, Sessions, Skills, Tasks, ToolApprovals, Triggers,
    Workflows,
};
use loamz_sandbox::HttpCodeRunner;
use tokio::signal::unix::{SignalKind, signal};

use crate::{
    auth::{KeysError, Verifier},
    code::{Code, QueryFiles},
    connections::{VaultError, WorkspaceConnections, open_vault},
    console::{self, ConsoleError},
    files::LocalFiles,
    knowledge::KnowledgeApi,
    router,
    sessions::{Peers, SignIns},
    settings::{Settings, SettingsError},
    spaces::Workspaces,
    state::App,
    web::Web,
    work,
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

/// The folder for the files this server keeps itself, when the operator named one.
fn own_files(settings: &Settings) -> Result<Option<LocalFiles>, StartError> {
    let Some(dir) = settings.files_dir() else {
        return Ok(None);
    };
    let files = LocalFiles::new(dir, settings.files_quota()?);
    files.map(Some).map_err(|source| StartError::Files {
        dir: dir.to_owned(),
        source,
    })
}

/// The code interpreter: a sandbox service of its own. Its data folder is the files folder, so that a conversation's files are the same
/// for both.
async fn code(
    settings: &Settings,
    files: Option<LocalFiles>,
) -> Result<Option<Arc<Code>>, StartError> {
    let Some((url, token)) = settings.sandbox()? else {
        return Ok(None);
    };
    let runner = HttpCodeRunner::new(url, token)?;
    let query_files = match settings.query_files_dir() {
        Some(path) => Some(QueryFiles::open(path, &runner).await?),
        None => None,
    };
    Ok(Some(Arc::new(
        Code::new(Arc::new(runner), files).with_query_files(query_files),
    )))
}

fn web(settings: &Settings, add_ons: &Registry) -> Web {
    if settings.web_on() {
        Web::enabled(settings.web_allows_http(), add_ons.web_search())
    } else {
        Web::default()
    }
}

/// Plain text is read here; everything else by a document reader, when one was added.
fn readers(add_ons: &Registry) -> Readers {
    let mut readers: Vec<Arc<dyn DocumentReader>> = vec![Arc::new(PlainText)];
    readers.extend(add_ons.document_readers().iter().cloned());
    if readers.len() == 1 {
        tracing::warn!(
            "no document reader is set up: knowledge imports read only text and Markdown"
        );
    }
    Readers(readers)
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
        sign_in_providers: settings.sign_in_providers(),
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

/// Runs the server. `add_ons` is everything it knows about the world outside.
pub async fn serve(settings: &Settings, add_ons: &Registry) -> Result<(), StartError> {
    let issuer = settings.issuer()?;
    let app = build_app(settings, add_ons, issuer).await?;
    work::start(&app).await;
    crate::events::spawn(app.clone(), Duration::from_secs(10));

    let listen = settings.listen();
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(%listen, "loamz-agents is ready");
    let runtime = app.runtime.clone();
    // It answers requests until its work has come to an end or a saved step: what is sent meanwhile is kept for the next server.
    axum::serve(listener, with_console(router(app), settings, issuer)?)
        .with_graceful_shutdown(async move {
            told_to_stop().await;
            tracing::info!("shutting down");
            runtime.close().await;
        })
        .await?;
    Ok(())
}

async fn knowledge(
    db: &Db,
    settings: &Settings,
    add_ons: &Registry,
    base: &str,
    key: &str,
) -> Result<KnowledgeApi, StartError> {
    Ok(KnowledgeApi {
        reader: Arc::new(readers(add_ons)),
        store: Knowledge::open(db.clone()).await?,
        imports: Imports::new(db.clone()),
        embedder: Arc::new(embedder(settings, base, key)?),
    })
}

fn turn_limits(settings: &Settings) -> TurnLimits {
    // Python may run for a minute and says itself when that is over.
    TurnLimits {
        tool_timeout: Duration::from_secs(90),
        context_tokens: settings.model_context(),
        ..TurnLimits::default()
    }
}

async fn build_app(
    settings: &Settings,
    add_ons: &Registry,
    issuer: &str,
) -> Result<Arc<App>, StartError> {
    let discovery = settings.discovery_url()?;
    let key = settings.openai_key()?;
    let base = settings.openai_base();
    let admins = settings.admins()?;
    let vault = open_vault(&settings.openbao())?;
    let files = own_files(settings)?;

    let db = Db::connect(&settings.database_url()?).await?;
    let verifier = Verifier::new(issuer, settings.audience()).discovering_at(discovery);
    realm_keys(&verifier).await?;

    let connections = Connections::new(db.clone());
    let tasks = Tasks::new(db.clone()).at(settings.address().to_owned());
    let app = Arc::new(App {
        workspaces: Workspaces {
            directory: Directory::new(db.clone()),
            admins,
        },
        connections: Arc::new(WorkspaceConnections::new(
            connections,
            add_ons.connection_kinds(),
            vault,
        )),
        web: web(settings, add_ons),
        skills: Skills::new(db.clone()),
        knowledge: knowledge(&db, settings, add_ons, base, &key).await?,
        sessions: Sessions::new(db.clone()),
        runtime: Runtime::new(Arc::new(tasks.clone()), places(settings), Timing::default()),
        tasks,
        lives: Lives::default(),
        sign_ins: SignIns::default(),
        peers: Peers::default(),
        turns: turn_limits(settings),
        budgets: Budgets::new(db.clone()),
        eraser: Eraser::new(db.clone()),
        events: Events::new(db.clone()),
        feed: Feed::new(db.clone()),
        tool_approvals: ToolApprovals::new(db.clone()),
        installs: Installs::new(db.clone()),
        agents: Agents::new(db.clone()),
        deployments: Deployments::new(db.clone()),
        approvals: Approvals::new(db.clone()),
        audit: Audit::new(db.clone()),
        triggers: Triggers::new(db.clone()),
        workflows: Workflows::new(db),
        code: code(settings, files.clone()).await?,
        files,
        voice: Arc::new(voice(settings, base, &key)?),
        model: Arc::new(OpenAi::new(base, key, settings.model())),
        verifier,
    });

    Ok(app)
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
