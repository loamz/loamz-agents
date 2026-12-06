use std::{env, io, net::SocketAddr, path::PathBuf, time::Duration};

use loamz_sandbox::{
    api::{self, Token},
    service::{Config, Limits, Platform, SANDBOX_UID, Service},
};
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    match env::args().nth(1).as_deref() {
        Some("openapi") => {
            print!("{}", api::yaml().map_err(io::Error::other)?);
            return Ok(());
        }
        Some(_) => return Err(io::Error::other("usage: loamz-sandbox [openapi]").into()),
        None => {}
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let config = config()?;
    let token_path = required_path("LOAMZ_SANDBOX_TOKEN_FILE")?;
    let canonical_token = token_path.canonicalize()?;
    for dir in [&config.data_root, &config.state_dir, &config.rootfs] {
        if canonical_token.starts_with(dir.canonicalize().unwrap_or_else(|_| dir.clone())) {
            return Err(io::Error::other(
                "sandbox token file must be outside data, state and rootfs",
            )
            .into());
        }
    }
    let token = Token::from_file(&canonical_token)?;
    let addr: SocketAddr = setting("LOAMZ_SANDBOX_LISTEN", "127.0.0.1:8091".parse()?)?;
    let listener = TcpListener::bind(addr).await?;
    let service = Service::new(config).await?;
    let routes = api::router(service.clone(), &token);
    drop(token);
    tracing::info!(%addr, "sandbox service ready");
    let result = axum::serve(listener, routes)
        .with_graceful_shutdown(shutdown())
        .await;
    service.shutdown().await;
    result?;
    Ok(())
}

fn config() -> io::Result<Config> {
    let limits = Limits::default();
    let platform = match env::var("LOAMZ_PLATFORM").as_deref() {
        Err(env::VarError::NotPresent) | Ok("systrap") => Platform::Systrap,
        Ok("ptrace") => Platform::Ptrace,
        _ => return Err(io::Error::other("LOAMZ_PLATFORM must be systrap or ptrace")),
    };
    Ok(Config {
        runsc: required_path("LOAMZ_RUNSC")?,
        rootfs: required_path("LOAMZ_ROOTFS")?,
        data_root: required_path("LOAMZ_SANDBOX_DATA")?,
        state_dir: required_path("LOAMZ_SANDBOX_STATE")?,
        development: setting("LOAMZ_SANDBOX_DEVELOPMENT", false)?,
        cgroup_parent: env::var_os("LOAMZ_SANDBOX_CGROUP_PARENT").map(PathBuf::from),
        platform,
        uid: setting("LOAMZ_SANDBOX_UID", SANDBOX_UID)?,
        limits: Limits {
            memory_bytes: setting("LOAMZ_SANDBOX_MEMORY_BYTES", limits.memory_bytes)?,
            processes: setting("LOAMZ_SANDBOX_PROCESSES", limits.processes)?,
            cpu_millis: setting("LOAMZ_SANDBOX_CPU_MILLIS", limits.cpu_millis)?,
            output_bytes: setting("LOAMZ_SANDBOX_OUTPUT_BYTES", limits.output_bytes)?,
        },
        max_sessions: setting("LOAMZ_SANDBOX_MAX_SESSIONS", 8)?,
        idle: Duration::from_secs(setting("LOAMZ_SANDBOX_IDLE_S", 600)?),
    })
}

fn required_path(name: &str) -> io::Result<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other(format!("{name} must be set")))
}

fn setting<T: std::str::FromStr>(name: &str, default: T) -> io::Result<T> {
    match env::var(name) {
        Ok(value) => value
            .parse()
            .map_err(|_| io::Error::other(format!("{name} is invalid"))),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(io::Error::other(error)),
    }
}

async fn shutdown() {
    if let Ok(mut term) = signal(SignalKind::terminate()) {
        tokio::select! {
            _ = term.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
    } else {
        let _ = tokio::signal::ctrl_c().await;
    }
}
