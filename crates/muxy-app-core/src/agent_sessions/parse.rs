use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use muxy_protocol::AgentProvider;
use serde_json::Value;

use super::{Session, normalize_title, normalized, valid_id};

const PREFIX_BYTES: u64 = 1024 * 1024;
const TAIL_BYTES: u64 = 64 * 1024;
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub(super) fn read_limit(length: u64) -> u64 {
    length.min(PREFIX_BYTES + TAIL_BYTES)
}

#[derive(Default)]
struct Metadata {
    id: Option<String>,
    directory: Option<PathBuf>,
    title: Option<String>,
    automatic_title: Option<String>,
    summary: Option<String>,
    prompt: Option<String>,
    child: bool,
    reject: bool,
}

pub(super) fn read(
    path: &Path,
    provider: AgentProvider,
    modified: SystemTime,
    budget: &mut u64,
) -> io::Result<Option<Session>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(None);
    }
    let length = file.metadata()?.len();
    let mut reader = BufReader::new(file.take(PREFIX_BYTES.min(*budget)));
    let mut metadata = Metadata::default();
    let mut line = Vec::new();
    let mut consumed = 0;
    let mut saw_newline = false;
    while reader.read_until(b'\n', &mut line)? > 0 {
        consumed += line.len() as u64;
        *budget = budget.saturating_sub(line.len() as u64);
        let ended = line.last() == Some(&b'\n');
        if (ended || (!saw_newline && consumed == length))
            && let Some(value) = json_record(&line)
        {
            metadata.visit(provider, &value, false);
        }
        saw_newline |= ended;
        line.clear();
    }
    if length > consumed {
        let mut file = reader.into_inner().into_inner();
        let start = consumed.max(length.saturating_sub(TAIL_BYTES));
        file.seek(SeekFrom::Start(start))?;
        let mut tail = BufReader::new(file.take(TAIL_BYTES.min(*budget)));
        if start > consumed {
            let read = tail.read_until(b'\n', &mut line)?;
            *budget = budget.saturating_sub(read as u64);
            line.clear();
        }
        while tail.read_until(b'\n', &mut line)? > 0 {
            *budget = budget.saturating_sub(line.len() as u64);
            if line.last() == Some(&b'\n')
                && let Some(value) = json_record(&line)
            {
                metadata.visit(provider, &value, true);
            }
            line.clear();
        }
    }
    if provider == AgentProvider::Cursor {
        sidecar_identity(path, "store.db", &mut metadata);
        if metadata.reject {
            return Ok(None);
        }
    } else if provider == AgentProvider::Grok {
        sidecar_identity(path, "session.sqlite", &mut metadata);
        if metadata.reject {
            return Ok(None);
        }
    }
    let Some(id) = metadata.id.filter(|id| valid_id(id)) else {
        return Ok(None);
    };
    let Some(directory) = metadata.directory.filter(|path| path.is_absolute()) else {
        return Ok(None);
    };
    if metadata.child {
        return Ok(None);
    }
    Ok(Some(Session {
        provider,
        title: metadata
            .title
            .or(metadata.automatic_title)
            .or(metadata.summary)
            .or(metadata.prompt)
            .unwrap_or_else(|| id.clone()),
        id,
        directory: normalized(&directory),
        path: path.to_path_buf(),
        modified,
    }))
}

impl Metadata {
    fn identity(&mut self, value: &Value, id: &str, cwd: &str) {
        if self.id.is_none() {
            self.id = value[id].as_str().map(str::to_owned);
        }
        if self.directory.is_none() {
            self.directory = value[cwd].as_str().map(PathBuf::from);
        }
    }

    fn prompt(&mut self, value: &Value) {
        if self.prompt.is_none() {
            self.prompt = text(value);
        }
    }

    fn visit(&mut self, provider: AgentProvider, value: &Value, tail: bool) {
        let kind = value["type"].as_str().unwrap_or_default();
        match provider {
            AgentProvider::Claude => {
                if !tail && matches!(kind, "user" | "assistant") {
                    self.identity(value, "sessionId", "cwd");
                    self.child |= value["isSidechain"] == true;
                }
                if kind == "custom-title" {
                    self.title = text(&value["customTitle"]);
                } else if kind == "ai-title" {
                    if let Some(title) = text(&value["aiTitle"]) {
                        self.automatic_title = Some(title);
                    }
                } else if kind == "summary" && self.summary.is_none() {
                    self.summary = text(&value["summary"]);
                } else if !tail && kind == "user" && value["isMeta"] != true {
                    self.prompt(&value["message"]["content"]);
                }
            }
            AgentProvider::Codex => {
                let payload = &value["payload"];
                if !tail && kind == "session_meta" {
                    self.identity(payload, "id", "cwd");
                    self.child |= payload["source"].get("subagent").is_some();
                } else if !tail && kind == "event_msg" && payload["type"] == "user_message" {
                    self.prompt(&payload["message"]);
                }
            }
            AgentProvider::Pi | AgentProvider::OhMyPi | AgentProvider::Droid => {
                if !tail && matches!(kind, "session" | "session_start") {
                    self.identity(value, "id", "cwd");
                    if self.title.is_none() {
                        self.title = text(&value["title"]);
                    }
                } else if matches!(kind, "session_info" | "title" | "title_change") {
                    self.title = text(&value["title"]).or_else(|| text(&value["name"]));
                } else if !tail && kind == "message" && value["message"]["role"] == "user" {
                    self.prompt(&value["message"]["content"]);
                }
            }
            AgentProvider::Copilot => {
                let data = &value["data"];
                if !tail && kind == "session.start" {
                    self.id = data["sessionId"].as_str().map(str::to_owned);
                    self.directory = data["context"]["cwd"].as_str().map(PathBuf::from);
                } else if kind == "session.title_changed" {
                    self.title = text(&data["title"]);
                } else if !tail && kind == "user.message" && value.get("agentId").is_none() {
                    self.prompt(&data["content"]);
                }
            }
            AgentProvider::Xal => {
                if !tail && kind == "meta" {
                    self.identity(&value["meta"], "id", "cwd");
                } else if kind == "event" && value["event"]["type"] == "session_title_changed" {
                    self.title = text(&value["event"]["title"]);
                } else if !tail {
                    for key in ["item", "event"] {
                        if value[key]["type"] == "user_message" {
                            self.prompt(&value[key]["text"]);
                        }
                    }
                }
            }
            AgentProvider::Cursor => {
                if value.get("schemaVersion").is_some() || value.get("hasConversation").is_some() {
                    self.reject |=
                        value["hasConversation"] != true || !value["createdAtMs"].is_number();
                    self.child |= value["isSubagent"] == true;
                    if self.directory.is_none() {
                        self.directory = value["cwd"].as_str().map(PathBuf::from);
                    }
                    if self.title.is_none() {
                        self.title = text(&value["title"]);
                    }
                }
            }
            AgentProvider::Grok => {
                if value.get("schemaVersion").is_some() || value.get("sessionId").is_some() {
                    let empty = value["latestRootBlobIdHex"].as_str() == Some(EMPTY_SHA256);
                    self.reject |=
                        !value["createdAtMs"].is_number() || value["isArchived"] == true || empty;
                    self.child |=
                        value["isSubagent"] == true || value["origin"].as_str() == Some("subagent");
                    if self.id.is_none() {
                        self.id = value["sessionId"].as_str().map(str::to_owned);
                    }
                    if self.directory.is_none() {
                        self.directory = value["workspacePaths"]
                            .as_array()
                            .and_then(|paths| paths.iter().find_map(Value::as_str))
                            .or_else(|| value["cwd"].as_str())
                            .map(PathBuf::from);
                    }
                    if self.title.is_none() {
                        self.title = text(&value["title"]);
                    }
                }
            }
            _ => {}
        }
    }
}

fn json_record(line: &[u8]) -> Option<Value> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.is_empty() {
        return None;
    }
    serde_json::from_slice(line).ok()
}

fn sidecar_identity(path: &Path, database: &str, metadata: &mut Metadata) {
    if !path.with_file_name(database).is_file() {
        metadata.reject = true;
        return;
    }
    if metadata.id.is_none() {
        metadata.id = path
            .parent()
            .and_then(|parent| parent.file_name())
            .map(|name| name.to_string_lossy().into_owned());
    }
}

fn text(value: &Value) -> Option<String> {
    if let Some(value) = value.as_str() {
        return normalize_title(value);
    }
    value.as_array()?.iter().find_map(|part| {
        matches!(part["type"].as_str(), Some("text" | "input_text"))
            .then(|| text(&part["text"]))
            .flatten()
    })
}
