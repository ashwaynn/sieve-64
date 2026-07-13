//! Persistent chess-engine process management over the UCI protocol.
//!
//! Owns a single long-lived engine child process and serializes access to its
//! stdin/stdout, so analysis requests reuse one warm process instead of paying the
//! startup cost of spawning a new one per request.

use std::path::Path;
use std::process::Stdio;

use anyhow::{bail, Context};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// A running chess-engine process, ready to receive UCI commands.
///
/// Owning both pipe ends behind `&mut self` methods makes access serialized by
/// construction: the borrow checker forbids two overlapping calls on one engine.
pub struct Engine {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Engine {
    /// Launch the engine binary and complete the UCI handshake.
    ///
    /// Returns only once the engine has answered `uciok`, so an `Engine` that
    /// exists is always initialized and ready to analyze.
    pub async fn spawn(path: &Path) -> anyhow::Result<Self> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("failed to spawn engine at {}", path.display()))?;

        let stdin = child
            .stdin
            .take()
            .context("engine child process has no stdin pipe")?;
        let stdout = child
            .stdout
            .take()
            .context("engine child process has no stdout pipe")?;

        let mut engine = Engine {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        };
        engine.handshake().await?;
        Ok(engine)
    }

    /// Terminate the engine process and reap it, so it is not left as a zombie.
    ///
    /// Takes `self` by value: shutting down consumes the engine, so it cannot be
    /// used afterwards.
    pub async fn shutdown(mut self) -> anyhow::Result<()> {
        self.child
            .kill()
            .await
            .context("failed to kill engine process")?;
        Ok(())
    }

    /// Send `uci` and read lines until the engine replies `uciok`.
    ///
    /// Private: a constructed `Engine` is already handshaked, so callers never
    /// sequence this themselves.
    async fn handshake(&mut self) -> anyhow::Result<()> {
        self.stdin
            .write_all(b"uci\n")
            .await
            .context("failed to send `uci` to engine")?;
        self.stdin
            .flush()
            .await
            .context("failed to flush `uci` to engine")?;

        let mut line = String::new();
        loop {
            line.clear();
            let bytes_read = self
                .stdout
                .read_line(&mut line)
                .await
                .context("failed to read engine output during handshake")?;
            if bytes_read == 0 {
                bail!("engine closed stdout before sending `uciok`");
            }
            if line.trim() == "uciok" {
                return Ok(());
            }
        }
    }
}
