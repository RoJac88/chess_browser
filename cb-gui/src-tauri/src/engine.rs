use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use vampirc_uci::parse_one;
use vampirc_uci::uci::{UciMessage, UciOptionConfig};
use vampirc_uci::Serializable;

use crate::dto::{EngineHandshakeDto, UciOptionDto};

const UCIOK_TIMEOUT: Duration = Duration::from_secs(10);
const READYOK_TIMEOUT: Duration = Duration::from_secs(5);

struct EngineProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl EngineProcess {
    fn spawn(path: &str) -> Result<Self, String> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to launch engine at {}: {}", path, e))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Engine stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Engine stdout unavailable".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    async fn send(&mut self, message: &UciMessage) -> Result<(), String> {
        self.stdin
            .write_all(message.serialize().as_bytes())
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))?;
        self.stdin
            .write_all(b"\n")
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))
    }

    async fn read_line(&mut self) -> Result<Option<String>, String> {
        loop {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .await
                .map_err(|e| format!("Failed to read from engine: {}", e))?;
            if read == 0 {
                return Ok(None);
            }
            let trimmed = line.trim_end().to_string();
            if !trimmed.is_empty() {
                return Ok(Some(trimmed));
            }
        }
    }

    async fn handshake(
        &mut self,
    ) -> Result<(Option<String>, Option<String>, Vec<UciOptionConfig>), String> {
        self.send(&UciMessage::Uci).await?;

        let startup = tokio::time::timeout(UCIOK_TIMEOUT, self.wait_until_uciok())
            .await
            .map_err(|_| "Handshake timed out - the engine did not respond to \"uci\".".to_string())??;
        let (name, author, options) = collect_startup(startup);

        self.send(&UciMessage::IsReady).await?;
        tokio::time::timeout(READYOK_TIMEOUT, self.wait_until_ready())
            .await
            .map_err(|_| "Handshake timed out - the engine did not become ready.".to_string())??;

        Ok((name, author, options))
    }

    async fn wait_until_uciok(&mut self) -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        loop {
            let line = self
                .read_line()
                .await?
                .ok_or_else(|| "Engine exited during handshake.".to_string())?;
            if matches!(parse_one(&line), UciMessage::UciOk) {
                return Ok(lines);
            }
            lines.push(line);
        }
    }

    async fn wait_until_ready(&mut self) -> Result<(), String> {
        loop {
            let line = self
                .read_line()
                .await?
                .ok_or_else(|| "Engine exited before becoming ready.".to_string())?;
            if matches!(parse_one(&line), UciMessage::ReadyOk) {
                return Ok(());
            }
        }
    }

    async fn quit(&mut self) {
        let _ = self.send(&UciMessage::Quit).await;
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

pub fn collect_startup(
    lines: impl IntoIterator<Item = String>,
) -> (Option<String>, Option<String>, Vec<UciOptionConfig>) {
    let mut name = None;
    let mut author = None;
    let mut options = Vec::new();
    for line in lines {
        match parse_one(&line) {
            UciMessage::Id {
                name: id_name,
                author: id_author,
            } => {
                if name.is_none() {
                    name = id_name;
                }
                if author.is_none() {
                    author = id_author;
                }
            }
            UciMessage::Option(option) => options.push(option),
            _ => {}
        }
    }
    (name, author, options)
}

fn engine_name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

#[tauri::command]
pub async fn engine_handshake(path: String) -> Result<EngineHandshakeDto, String> {
    let mut process = EngineProcess::spawn(&path)?;
    let result = process.handshake().await;
    process.quit().await;
    let (name, author, options) = result?;
    Ok(EngineHandshakeDto {
        name: name.unwrap_or_else(|| engine_name_from_path(&path)),
        author,
        options: options.iter().map(UciOptionDto::from).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOCKFISH_STARTUP: &str = "\
Stockfish 18 by the Stockfish developers (see AUTHORS file)
id name Stockfish 18
id author the Stockfish developers (see AUTHORS file)

option name Debug Log File type string default <empty>
option name NumaPolicy type string default auto
option name Threads type spin default 1 min 1 max 1024
option name Hash type spin default 16 min 1 max 33554432
option name Clear Hash type button
option name Ponder type check default false
option name MultiPV type spin default 1 min 1 max 256
option name Skill Level type spin default 20 min 0 max 20
option name Move Overhead type spin default 10 min 0 max 5000
option name UCI_Chess960 type check default false
uciok";

    #[test]
    fn collect_startup_extracts_identity_and_options() {
        let (name, author, options) = collect_startup(STOCKFISH_STARTUP.lines().map(str::to_string));
        assert_eq!(name.as_deref(), Some("Stockfish 18"));
        assert_eq!(
            author.as_deref(),
            Some("the Stockfish developers (see AUTHORS file)")
        );
        assert_eq!(options.len(), 10);
        assert_eq!(options[0].get_name(), "Debug Log File");
        assert_eq!(options[0].get_type_str(), "string");
        assert_eq!(options[1].get_name(), "NumaPolicy");
        assert_eq!(options[2].get_type_str(), "spin");
        assert_eq!(options[2].get_name(), "Threads");
        assert_eq!(options[4].get_type_str(), "button");
        assert_eq!(options[5].get_type_str(), "check");
    }

    #[test]
    fn collect_startup_parses_combo_variants() {
        let line = "option name Style type combo default Solid var Solid var Normal var Risky";
        let (_, _, options) = collect_startup(vec![line.to_string()]);
        assert_eq!(options.len(), 1);
        match &options[0] {
            UciOptionConfig::Combo { default, var, .. } => {
                assert_eq!(default.as_deref(), Some("Solid"));
                assert_eq!(var, &["Solid", "Normal", "Risky"]);
            }
            other => panic!("expected combo option, got {:?}", other),
        }
    }

    #[test]
    fn collect_startup_keeps_first_id() {
        let lines = vec![
            "id name Engine A".to_string(),
            "id author First Author".to_string(),
            "id name Engine B".to_string(),
        ];
        let (name, author, _) = collect_startup(lines);
        assert_eq!(name.as_deref(), Some("Engine A"));
        assert_eq!(author.as_deref(), Some("First Author"));
    }

    #[test]
    fn engine_name_from_path_falls_back_to_basename() {
        assert_eq!(engine_name_from_path("/usr/bin/stockfish"), "stockfish");
        assert_eq!(engine_name_from_path("stockfish"), "stockfish");
    }
}
