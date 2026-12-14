//! The opt-in prompt log of docs/contract/agent.md section 4.9: with `AGENT_PROMPT_LOG` set,
//! every request the api sends to the model is appended to that file as one JSON line, so a
//! person can read what left the server. Unset, nothing is written.
//!
//! The hook is one `ChatModel` wrapper, `Logged`, put around the model where a turn starts
//! (`routes::agent` for 4.1 and 4.2, the `agent_eval` CLI per request): every model call of a
//! turn goes through it whatever the model is, the gateway in production or a scripted one in
//! tests. The `messages` it writes come from `llm::messages_json`, the function that builds the
//! gateway's body, so the line shows exactly what the gateway gets. The key, the headers, the
//! URL and the model name are never in it.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use super::llm::{ChatModel, Message, ModelFuture, ToolChoice, messages_json};

/// Which turn sent a request: the `turn` member of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnKind {
    /// `POST /agent/suggest` (section 4.1), its planning call included.
    Suggest,
    /// `POST /agent/schedule` (section 4.2), its repair rounds included.
    Schedule,
    /// The `agent_eval` CLI; the conversation is the eval request's id.
    Eval,
}

impl TurnKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TurnKind::Suggest => "suggest",
            TurnKind::Schedule => "schedule",
            TurnKind::Eval => "eval",
        }
    }
}

/// The names of the tools a request declares, from their OpenAI `function` specs.
fn tool_names(tools: &[Value]) -> Vec<&str> {
    tools
        .iter()
        .filter_map(|t| t.get("function")?.get("name")?.as_str())
        .collect()
}

/// One line of the log: the request's messages and tool names, with when and for which turn.
pub fn line(
    at: DateTime<Utc>,
    turn: TurnKind,
    conversation: &str,
    messages: &[Message],
    tools: &[Value],
    choice: ToolChoice,
) -> Value {
    json!({
        "at": at.to_rfc3339_opts(SecondsFormat::Millis, true),
        "turn": turn.as_str(),
        "conversationId": conversation,
        "toolChoice": choice.as_str(),
        "tools": tool_names(tools),
        "messages": messages_json(messages),
    })
}

/// The file named by `AGENT_PROMPT_LOG`.
#[derive(Debug)]
pub struct PromptLog {
    path: PathBuf,
    /// One writer at a time, so lines of concurrent turns never interleave.
    lock: Mutex<()>,
}

impl PromptLog {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one line for a request about to be sent. A failed write is only logged: the log
    /// is for inspection and never stops a turn.
    pub fn record(
        &self,
        turn: TurnKind,
        conversation: &str,
        messages: &[Message],
        tools: &[Value],
        choice: ToolChoice,
    ) {
        let mut text = line(Utc::now(), turn, conversation, messages, tools, choice).to_string();
        text.push('\n');
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let written = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        if let Err(e) = written {
            tracing::warn!(
                error = %e,
                path = %self.path.display(),
                "AGENT_PROMPT_LOG could not be appended to"
            );
        }
    }
}

/// `inner`, each request first written to `log` when there is one.
pub struct Logged<'a> {
    inner: &'a dyn ChatModel,
    log: Option<&'a PromptLog>,
    turn: TurnKind,
    conversation: String,
}

impl<'a> Logged<'a> {
    pub fn new(
        inner: &'a dyn ChatModel,
        log: Option<&'a PromptLog>,
        turn: TurnKind,
        conversation: impl Into<String>,
    ) -> Self {
        Self {
            inner,
            log,
            turn,
            conversation: conversation.into(),
        }
    }
}

impl ChatModel for Logged<'_> {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        if let Some(log) = self.log {
            log.record(self.turn, &self.conversation, messages, tools, choice);
        }
        self.inner.complete(messages, tools, choice, timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_the_tools_and_carries_the_gateways_messages() {
        let at = DateTime::parse_from_rfc3339("2026-12-14T03:15:00.123Z")
            .unwrap()
            .with_timezone(&Utc);
        let messages = [Message::System("s".into()), Message::User("u".into())];
        let tools = [json!({ "type": "function", "function": { "name": "get_menu" } })];
        let v = line(
            at,
            TurnKind::Schedule,
            "c-1",
            &messages,
            &tools,
            ToolChoice::None,
        );
        assert_eq!(
            v,
            json!({
                "at": "2026-12-14T03:15:00.123Z",
                "turn": "schedule",
                "conversationId": "c-1",
                "toolChoice": "none",
                "tools": ["get_menu"],
                "messages": [
                    { "role": "system", "content": "s" },
                    { "role": "user", "content": "u" }
                ],
            })
        );
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_not_an_error() {
        let log = PromptLog::new(std::env::temp_dir().join("no-such-dir-atp").join("x.jsonl"));
        log.record(TurnKind::Eval, "r1", &[], &[], ToolChoice::Auto);
        assert!(!log.path().exists());
    }
}
