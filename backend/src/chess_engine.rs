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

use crate::notation::validate_fen;

pub mod parser;

/// Number of principal variations (top lines) the engine reports per position.
const MULTIPV: u32 = 3;

/// Default search depth (plies) per analysis; a configurable default.
const SEARCH_DEPTH: u32 = 20;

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
        engine.configure().await?;
        Ok(engine)
    }

    /// Terminate the engine process and reap it, so it is not left as a zombie.
    ///
    /// Takes `self` by value: shutting down consumes the engine, so it cannot be
    /// used afterwards.
    pub async fn shutdown(mut self) -> anyhow::Result<()> {
        self.kill().await
    }

    /// Force-kill and reap the engine process, without consuming `self`.
    ///
    /// Unlike [`shutdown`](Self::shutdown), takes `&mut self` so a caller holding
    /// the engine (e.g. behind a lock) can discard a wedged process and replace it
    /// in place with a freshly spawned one. `kill` sends SIGKILL, which the kernel
    /// enforces even on an unresponsive process.
    pub async fn kill(&mut self) -> anyhow::Result<()> {
        self.child
            .kill()
            .await
            .context("failed to kill engine process")?;
        Ok(())
    }

    /// Analyze `fen` and return the engine's principal variations (the top
    /// `MULTIPV` lines) as typed [`parser::EngineLine`]s, deepest per rank.
    ///
    /// The FEN is validated first: untrusted input must never reach the engine,
    /// where a malformed position could hang or crash it.
    pub async fn analyze(&mut self, fen: &str) -> anyhow::Result<Vec<parser::EngineLine>> {
        if !validate_fen(fen) {
            bail!("refusing to analyze invalid FEN: {fen}");
        }
        self.send(&format!("position fen {fen}")).await?;
        self.send(&format!("go depth {SEARCH_DEPTH}")).await?;
        let raw = self.read_until("bestmove").await?;
        Ok(parser::top_lines(&raw))
    }

    /// Send `uci` and read until the engine replies `uciok`.
    ///
    /// Private: a constructed `Engine` is already handshaked, so callers never
    /// sequence this themselves.
    async fn handshake(&mut self) -> anyhow::Result<()> {
        self.send("uci").await?;
        self.read_until("uciok").await?;
        Ok(())
    }

    /// Configure engine options (MultiPV) and wait for the engine to acknowledge
    /// via `isready`/`readyok` before any analysis runs.
    async fn configure(&mut self) -> anyhow::Result<()> {
        self.send(&format!("setoption name MultiPV value {MULTIPV}"))
            .await?;
        self.send("isready").await?;
        self.read_until("readyok").await?;
        Ok(())
    }

    /// Write one UCI command to the engine's stdin, newline-terminated and flushed.
    /// Callers pass the command without the trailing newline.
    async fn send(&mut self, command: &str) -> anyhow::Result<()> {
        self.stdin
            .write_all(command.as_bytes())
            .await
            .with_context(|| format!("failed to send `{command}` to engine"))?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;
        Ok(())
    }

    /// Read engine output line by line until a line begins with `terminator`,
    /// returning the (trimmed) lines seen before it — the terminator line itself
    /// is consumed, not returned.
    ///
    /// `read_line` returning `Ok(0)` means EOF (the engine closed stdout / died),
    /// so we `bail!` rather than loop forever.
    async fn read_until(&mut self, terminator: &str) -> anyhow::Result<Vec<String>> {
        let mut lines = Vec::new();
        let mut buf = String::new();
        loop {
            buf.clear();
            let bytes_read = self
                .stdout
                .read_line(&mut buf)
                .await
                .context("failed to read engine output")?;
            if bytes_read == 0 {
                bail!("engine closed stdout before sending `{terminator}`");
            }
            let line = buf.trim();
            if line.starts_with(terminator) {
                return Ok(lines);
            }
            lines.push(line.to_owned());
        }
    }
}
