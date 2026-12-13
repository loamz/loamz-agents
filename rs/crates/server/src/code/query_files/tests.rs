#![allow(clippy::unwrap_used)]

use super::*;
use loamz_sandbox::Session;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Runner {
    revoke: Arc<AtomicBool>,
    revoke_on_exec: AtomicBool,
    closed: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl CodeRunner for Runner {
    async fn open(&self, request: OpenSession) -> Result<Session, Error> {
        if request.id != "conversation" {
            assert_eq!(request.mounts.len(), 1);
            assert_eq!(
                request.mounts[0].source,
                format!("query-files/{}", request.id)
            );
            assert_eq!(request.mounts[0].target, "/workspace");
            assert!(request.mounts[0].read_only);
        }
        Ok(Session { id: request.id })
    }

    async fn exec(&self, id: &str, _: ExecRequest) -> Result<ExecResult, Error> {
        if self.revoke_on_exec.load(Ordering::SeqCst) {
            self.revoke.store(true, Ordering::SeqCst);
        }
        Ok(ExecResult {
            ok: true,
            stdout: id.into(),
            stderr: String::new(),
            truncated: false,
            files: vec![],
        })
    }

    async fn close(&self, id: &str) -> Result<(), Error> {
        self.closed.lock().unwrap().push(id.into());
        Ok(())
    }
}

/// A result that may be seen until it is taken back.
struct Governed {
    content: Vec<u8>,
    revoked: Arc<AtomicBool>,
}

#[async_trait]
impl GovernedFile for Governed {
    fn extension(&self) -> &'static str {
        "arrow"
    }

    fn size(&self) -> usize {
        self.content.len()
    }

    async fn content(&self) -> Result<Vec<u8>, ToolError> {
        Ok(self.content.clone())
    }

    async fn check_access(&self) -> Result<(), ToolError> {
        if self.revoked.load(Ordering::SeqCst) {
            return Err(ToolError::Failed("it is no longer available".into()));
        }
        Ok(())
    }
}

#[tokio::test]
async fn file_run_switches_interpreters_and_discards_output_after_revocation() {
    let runner = Arc::new(Runner::default());
    let shared = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&shared).unwrap();
    let files = QueryFiles::open(&shared, runner.as_ref()).await.unwrap();
    let run = files.run(runner.clone());
    let code = Arc::new(super::super::Code::new(runner.clone(), None));
    let conversation = super::super::Session::Conversation("conversation".into());
    let tool = code.tool_for_run("workspace", &conversation, Some(run.clone()));
    let call = || tool.call("op", json!({"code":"print('hello')"}));
    assert!(call().await.unwrap().output.text.contains("conversation"));

    let size = 16;
    let governed = Governed {
        content: vec![0xff; size],
        revoked: runner.revoke.clone(),
    };
    let path = run.deliver(Box::new(governed)).await.unwrap();
    assert_eq!(Path::new(&path).parent(), Some(Path::new("/workspace")));
    run.charge(4).await.unwrap();
    assert_eq!(run.lock().await.used, size + 4);
    let filename = Path::new(&path).file_name().unwrap();
    let folder = run.root.join(&run.id);
    assert_eq!(
        fs::metadata(folder.join(filename)).unwrap().len(),
        size as u64
    );
    assert!(call().await.unwrap().output.text.contains(&run.id));
    runner.revoke_on_exec.store(true, Ordering::SeqCst);
    assert!(call().await.is_err());
    assert!(!folder.exists());
    assert!(
        call().await.is_err(),
        "a revoked file run must not fall back"
    );
    assert_eq!(*runner.closed.lock().unwrap(), vec![run.id.clone()]);
    assert!(
        code.tool_for_run("workspace", &conversation, Some(files.run(runner.clone())))
            .call("op", json!({"code":"print('hello')"}))
            .await
            .unwrap()
            .output
            .text
            .contains("conversation")
    );

    // Run folders and an interrupted staging file are cleaned following a restart.
    let leftover = files.run(runner.clone());
    fs::create_dir(files.root.join(&leftover.id)).unwrap();
    let pending = files.root.join(format!("{}.pending", leftover.id));
    fs::write(&pending, b"abandoned").unwrap();
    drop(files);
    let reopened = QueryFiles::open(&shared, runner.as_ref()).await.unwrap();
    assert!(!reopened.root.join(&leftover.id).exists());
    assert!(!pending.exists());
    assert!(runner.closed.lock().unwrap().contains(&leftover.id));
    drop(reopened);
    fs::remove_dir_all(shared).unwrap();
}

#[tokio::test]
async fn concurrent_reservations_share_the_run_budget() {
    let run = Mutex::new(Delivery::default());
    let (first, second) = tokio::join!(async { run.lock().await.charge(BUDGET - 1) }, async {
        run.lock().await.charge(BUDGET - 1)
    });
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(run.lock().await.used, BUDGET - 1);
}
