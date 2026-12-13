//! Session ownership and lifecycle. The service has no database or model credentials.

use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::Mutex;

use crate::{
    Error, ExecRequest, ExecResult, Mount, OpenSession, Session,
    exec::{Runtime, Worker, cgroup_parent, open_root},
    files::{private_dir, runtime_error},
    model::plain_id,
};

pub use crate::{
    exec::Platform,
    spec::{Limits, SANDBOX_UID},
};

pub struct Config {
    pub runsc: PathBuf,
    pub rootfs: PathBuf,
    pub data_root: PathBuf,
    pub state_dir: PathBuf,
    pub platform: Platform,
    pub development: bool,
    /// The user the guest runs as in production; files it writes into a mount belong to it. Never 0.
    pub uid: u32,
    pub cgroup_parent: Option<PathBuf>,
    pub limits: Limits,
    pub max_sessions: usize,
    pub idle: Duration,
}

struct Live {
    worker: Option<Worker>,
    idle_since: Instant,
}

struct Slot {
    mounts: Vec<Mount>,
    live: Arc<Mutex<Live>>,
}

struct Inner {
    runtime: Runtime,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    max_sessions: usize,
    idle: Duration,
    stopping: AtomicBool,
}

#[derive(Clone)]
pub struct Service(Arc<Inner>);

impl Service {
    /// Start only after a real interpreter has booted with the configured isolation.
    pub async fn new(config: Config) -> Result<Self, Error> {
        if !config.limits.valid()
            || !(1..=128).contains(&config.max_sessions)
            || config.idle.is_zero()
            || config.uid == 0
        {
            return Err(Error::Invalid);
        }
        let cgroup_parent = if config.development {
            tracing::warn!("sandbox development mode is on, host cgroup limits are disabled");
            None
        } else {
            Some(cgroup_parent(config.cgroup_parent).map_err(runtime_error)?)
        };
        let state = open_state(&config.state_dir)?;
        let rootfs = fs::canonicalize(config.rootfs).map_err(runtime_error)?;
        let data = fs::canonicalize(config.data_root).map_err(runtime_error)?;
        let runsc = fs::canonicalize(config.runsc).map_err(runtime_error)?;
        if !rootfs.join("usr/local/bin/python3").is_file()
            || overlaps(&rootfs, &data)
            || overlaps(&rootfs, &state)
            || overlaps(&data, &state)
            || runsc.starts_with(&data)
            || runsc.starts_with(&state)
        {
            return Err(Error::Invalid);
        }
        let lock = lock_state_directory(&state)?;
        let runtime = Runtime {
            runsc,
            rootfs,
            state,
            data_root: open_root(&data)?,
            platform: config.platform,
            limits: config.limits,
            cgroup_parent,
            uid: config.uid,
            healthy: AtomicBool::new(true),
            _lock: lock,
        };
        runtime.recover().await?;
        runtime.start(&[]).await?.stop(&runtime).await;
        if !runtime.healthy.load(Ordering::Acquire) {
            return Err(Error::Unavailable);
        }
        let inner = Arc::new(Inner {
            runtime,
            slots: Mutex::new(HashMap::new()),
            max_sessions: config.max_sessions,
            idle: config.idle,
            stopping: AtomicBool::new(false),
        });
        Self::start_expiry_loop(&inner, config.idle);
        Ok(Self(inner))
    }

    fn start_expiry_loop(inner: &Arc<Inner>, idle: Duration) {
        let weak = Arc::downgrade(inner);
        tokio::spawn(async move {
            let tick = idle.min(Duration::from_secs(30));
            loop {
                tokio::time::sleep(tick).await;
                let Some(inner) = weak.upgrade() else { break };
                let service = Self(inner);
                if service.0.stopping.load(Ordering::Acquire) {
                    break;
                }
                service.expire().await;
            }
        });
    }

    #[must_use]
    pub fn available(&self) -> bool {
        self.0.runtime.healthy.load(Ordering::Acquire) && !self.0.stopping.load(Ordering::Acquire)
    }

    pub async fn open(&self, mut request: OpenSession) -> Result<Session, Error> {
        request.validate()?;
        let mut slots = self.0.slots.lock().await;
        if !self.available() {
            return Err(Error::Unavailable);
        }
        if let Some(slot) = slots.get(&request.id).cloned() {
            drop(slots);
            if slot.mounts != request.mounts {
                return Err(Error::Conflict);
            }
            let mut live = slot.live.lock().await;
            return if live.worker.is_some() {
                live.idle_since = Instant::now();
                Ok(Session { id: request.id })
            } else {
                Err(Error::Gone)
            };
        }
        if slots.len() >= self.0.max_sessions {
            return Err(Error::AtCapacity);
        }
        let live = Arc::new(Mutex::new(Live {
            worker: None,
            idle_since: Instant::now(),
        }));
        let mut starting = Arc::clone(&live)
            .try_lock_owned()
            .map_err(|_| Error::Unavailable)?;
        let slot = Arc::new(Slot {
            mounts: request.mounts,
            live,
        });
        slots.insert(request.id.clone(), Arc::clone(&slot));
        drop(slots);
        let service = self.clone();
        // HTTP cancellation must not leave a half-started sandbox in the registry.
        tokio::spawn(async move {
            match service.0.runtime.start(&slot.mounts).await {
                Ok(worker) => {
                    starting.worker = Some(worker);
                    starting.idle_since = Instant::now();
                    Ok(Session { id: request.id })
                }
                Err(error) => {
                    service.remove(&request.id, &slot).await;
                    Err(error)
                }
            }
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    pub async fn exec(&self, id: &str, request: ExecRequest) -> Result<ExecResult, Error> {
        request.validate()?;
        if !self.available() {
            return Err(Error::Unavailable);
        }
        let slot = self.get(id).await?;
        let mut live = Arc::clone(&slot.live)
            .try_lock_owned()
            .map_err(|_| Error::Conflict)?;
        let service = self.clone();
        tokio::spawn(async move {
            let worker = live.worker.as_mut().ok_or(Error::Gone)?;
            let result = worker.execute(&service.0.runtime, request).await;
            if result.is_err()
                && let Some(worker) = live.worker.take()
            {
                worker.stop(&service.0.runtime).await;
            }
            live.idle_since = Instant::now();
            result
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    pub async fn close(&self, id: &str) -> Result<(), Error> {
        let slot = self.get(id).await?;
        let mut live = Arc::clone(&slot.live).lock_owned().await;
        let service = self.clone();
        let id = id.to_owned();
        tokio::spawn(async move {
            service.retire(&id, &slot, &mut live).await;
        })
        .await
        .map_err(|_| Error::Unavailable)?;
        if self.0.runtime.healthy.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Error::Unavailable)
        }
    }

    pub async fn shutdown(&self) {
        self.0.stopping.store(true, Ordering::Release);
        for (id, slot) in self.slots().await {
            let mut live = slot.live.lock().await;
            self.retire(&id, &slot, &mut live).await;
        }
    }

    async fn slots(&self) -> Vec<(String, Arc<Slot>)> {
        self.0
            .slots
            .lock()
            .await
            .iter()
            .map(|(id, slot)| (id.clone(), Arc::clone(slot)))
            .collect()
    }

    async fn expire(&self) {
        for (id, slot) in self.slots().await {
            if let Ok(mut live) = slot.live.try_lock()
                && live.idle_since.elapsed() >= self.0.idle
            {
                self.retire(&id, &slot, &mut live).await;
            }
        }
    }

    async fn get(&self, id: &str) -> Result<Arc<Slot>, Error> {
        if !plain_id(id) {
            return Err(Error::Invalid);
        }
        self.0
            .slots
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or(Error::NotFound)
    }

    async fn retire(&self, id: &str, slot: &Arc<Slot>, live: &mut Live) {
        if let Some(worker) = live.worker.take() {
            worker.stop(&self.0.runtime).await;
        }
        self.remove(id, slot).await;
    }

    async fn remove(&self, id: &str, slot: &Arc<Slot>) {
        let mut slots = self.0.slots.lock().await;
        if slots
            .get(id)
            .is_some_and(|stored| Arc::ptr_eq(stored, slot))
        {
            slots.remove(id);
        }
    }
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn open_state(path: &Path) -> Result<PathBuf, Error> {
    match private_dir(path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        result => result.map_err(runtime_error)?,
    }
    let meta = fs::symlink_metadata(path).map_err(runtime_error)?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        tracing::error!("sandbox state directory must belong to the service and be private");
        return Err(Error::Invalid);
    }
    fs::canonicalize(path).map_err(runtime_error)
}

fn lock_state_directory(state: &Path) -> Result<fs::File, Error> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(state.join("service.lock"))
        .map_err(runtime_error)?;
    lock.try_lock().map_err(|error| {
            tracing::error!(%error, "the sandbox state directory is already in use or cannot be locked");
            Error::Unavailable
        })?;
    Ok(lock)
}
