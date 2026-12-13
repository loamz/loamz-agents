//! One interpreter session. Resume the container just for the exchange,
//! then freeze it before comparing the workspace snapshots.

use super::{Runtime, STOP_LIMIT, cgroup::report_limits_hit};
use crate::{
    Error, ExecRequest, ExecResult,
    files::{Bundle, Snapshot, runtime_error},
};
use serde::Deserialize;
use std::time::Duration;
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout},
    task::JoinHandle,
    time::timeout,
};

pub struct Worker {
    pub(super) id: String,
    bundle: Bundle,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    runtime_stderr: Option<JoinHandle<Vec<u8>>>,
    output_bytes: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ok: bool,
    stdout: String,
    stderr: String,
    truncated: bool,
}

impl Worker {
    pub(super) fn new(id: String, bundle: Bundle, mut child: Child, output_bytes: usize) -> Self {
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map(BufReader::new);
        // Keep a small fixed prefix of startup diagnostics separate from anything returned to callers.
        let runtime_stderr = child.stderr.take().map(|mut stderr| {
            tokio::spawn(async move {
                let mut first = Vec::new();
                let mut buf = [0u8; 4096];
                while let Ok(n @ 1..) = stderr.read(&mut buf).await {
                    let keep = (4096usize - first.len()).min(n);
                    first.extend_from_slice(&buf[..keep]);
                }
                first
            })
        });
        Self {
            id,
            bundle,
            child,
            stdin,
            stdout,
            runtime_stderr,
            output_bytes,
        }
    }

    pub(super) async fn ready(&mut self) -> Result<(), Error> {
        let stdout = self.stdout.as_mut().ok_or(Error::Unavailable)?;
        let reply = read_frame(stdout, 64).await?;
        let ready: serde_json::Value =
            serde_json::from_slice(&reply).map_err(|_| Error::Unavailable)?;
        if ready != serde_json::json!({"ready": true}) {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    pub async fn execute(
        &mut self,
        runtime: &Runtime,
        request: ExecRequest,
    ) -> Result<ExecResult, Error> {
        let duration = Duration::from_millis(request.timeout_ms);
        timeout(duration, self.call(runtime, request))
            .await
            .map_err(|_| Error::Timeout)?
    }

    async fn call(&mut self, runtime: &Runtime, request: ExecRequest) -> Result<ExecResult, Error> {
        if self.child.try_wait().map_err(runtime_error)?.is_some() {
            return Err(Error::Gone);
        }
        let before = self.snapshot().await?;
        runtime.control("resume", &self.id).await?;
        let reply = self.exchange(&request).await?;
        // Freeze the whole sandbox, including guest background work, between calls.
        runtime.control("pause", &self.id).await?;
        let (files, omitted) = before.changes(self.snapshot().await?);
        Ok(ExecResult {
            ok: reply.ok,
            stdout: reply.stdout,
            stderr: reply.stderr,
            truncated: reply.truncated || omitted,
            files,
        })
    }

    async fn exchange(&mut self, request: &ExecRequest) -> Result<Reply, Error> {
        let mut wire = serde_json::to_vec(request).map_err(|_| Error::Unavailable)?;
        wire.push(b'\n');
        self.stdin
            .as_mut()
            .ok_or(Error::Gone)?
            .write_all(&wire)
            .await
            .map_err(|_| Error::Gone)?;
        let stdout = self.stdout.as_mut().ok_or(Error::Gone)?;
        let frame = read_frame(stdout, self.output_bytes * 6 + 1024).await?;
        let mut reply: Reply = serde_json::from_slice(&frame).map_err(|_| Error::Gone)?;
        // The guest's response is untrusted. Enforce the byte budget after JSON and UTF-8 decoding.
        let truncated = trim(&mut reply.stdout, self.output_bytes / 2)
            | trim(&mut reply.stderr, self.output_bytes / 2);
        reply.truncated |= truncated;
        Ok(reply)
    }

    async fn snapshot(&self) -> Result<Snapshot, Error> {
        let fd = self.bundle.workspace.as_ref().ok_or(Error::Unavailable)?;
        let fd = rustix::io::dup(fd).map_err(|e| runtime_error(e.into()))?;
        tokio::task::spawn_blocking(move || Snapshot::read(&fd))
            .await
            .map_err(|_| Error::Unavailable)
    }

    pub async fn stop(mut self, runtime: &Runtime) -> String {
        if let Some(parent) = &runtime.cgroup_parent {
            report_limits_hit(&parent.join(&self.id));
        }
        let deleted = runtime.delete(&self.id).await;
        if timeout(STOP_LIMIT, self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
        let diagnostic = if let Some(mut reader) = self.runtime_stderr.take() {
            if let Ok(Ok(log)) = timeout(Duration::from_millis(100), &mut reader).await {
                log
            } else {
                reader.abort();
                Vec::new()
            }
        } else {
            Vec::new()
        };
        if !deleted {
            // Preserve the bundle for recovery by the next service instance.
            self.bundle.preserve();
        }
        String::from_utf8_lossy(&diagnostic).into_owned()
    }
}

// Read only one complete frame and never allocate past the declared cap, even if the guest sends no newline.
pub(super) async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
    limit: usize,
) -> Result<Vec<u8>, Error> {
    let mut frame = Vec::new();
    loop {
        let buf = reader.fill_buf().await.map_err(|_| Error::Gone)?;
        if buf.is_empty() {
            return Err(Error::Gone);
        }
        let end = buf.iter().position(|b| *b == b'\n');
        let count = end.map_or(buf.len(), |pos| pos + 1);
        if frame.len() + count > limit {
            return Err(Error::Gone);
        }
        frame.extend_from_slice(&buf[..count]);
        reader.consume(count);
        if end.is_some() {
            return Ok(frame);
        }
    }
}

pub(super) fn trim(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    text.truncate(text.floor_char_boundary(limit));
    true
}
