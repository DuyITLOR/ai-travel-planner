//! One stored log line, the query of admin.md 5.18 and its response.

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// admin.md 5.18: lines older than this are deleted.
pub const RETENTION: TimeDelta = TimeDelta::days(14);
/// admin.md 5.18: at most this many lines with `?id`.
pub const BY_ID_MAX: usize = 500;
/// admin.md 5.18: at most this many lines without `?id`.
pub const LATEST_MAX: usize = 200;
/// The ids kept for one line. A line names a handful; the cap only bounds a pathological one.
pub const IDS_PER_LINE_MAX: usize = 32;

/// One row of `api_logs`: the stdout line (`line`) with the columns it is searched by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredLine {
    pub time: DateTime<Utc>,
    pub level: String,
    pub target: String,
    pub message: String,
    pub ids: Vec<Uuid>,
    /// The JSON object of agent.md 4.10 "Định dạng log của api", values cut to 2 KiB.
    pub line: Value,
}

/// `?level` of 5.18: this level and the ones above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinLevel {
    Warn,
    Error,
}

impl MinLevel {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "WARN" => Some(Self::Warn),
            "ERROR" => Some(Self::Error),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    /// The line levels this one lets through.
    pub fn levels(self) -> &'static [&'static str] {
        match self {
            Self::Warn => &["WARN", "ERROR"],
            Self::Error => &["ERROR"],
        }
    }
}

/// What 5.18 asks the store for: `from <= time <= to`, newest first, at most `limit`.
#[derive(Debug, Clone, PartialEq)]
pub struct LogQuery {
    pub id: Option<Uuid>,
    pub level: Option<MinLevel>,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub limit: usize,
}

impl LogQuery {
    pub fn matches(&self, line: &StoredLine) -> bool {
        line.time >= self.from
            && line.time <= self.to
            && self.id.is_none_or(|id| line.ids.contains(&id))
            && self
                .level
                .is_none_or(|l| l.levels().contains(&line.level.as_str()))
    }
}

/// Adds every UUID of `text` in its 36-character hyphenated form to `ids`, once each.
pub fn collect_ids(text: &str, ids: &mut Vec<Uuid>) {
    let tokens = text.split(|c: char| !(c.is_ascii_hexdigit() || c == '-'));
    for token in tokens.filter(|t| t.len() == 36) {
        if ids.len() >= IDS_PER_LINE_MAX {
            return;
        }
        if let Ok(id) = Uuid::parse_str(token)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
}

fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// 5.18: one line of `lines`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntryView {
    pub time: String,
    pub level: String,
    pub target: String,
    pub message: String,
    pub fields: Map<String, Value>,
    pub run_id: Option<String>,
    pub conversation_id: Option<String>,
    pub turn: Option<String>,
    pub ids: Vec<Uuid>,
}

impl LogEntryView {
    pub fn new(l: &StoredLine) -> Self {
        let text = |key: &str| l.line.get(key).and_then(Value::as_str).map(str::to_string);
        let fields = l
            .line
            .get("fields")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        Self {
            time: timestamp(l.time),
            level: l.level.clone(),
            target: l.target.clone(),
            message: l.message.clone(),
            fields,
            run_id: text("run_id"),
            conversation_id: text("conversation_id"),
            turn: text("turn"),
            ids: l.ids.clone(),
        }
    }
}

/// 5.18: the response.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogSearchView {
    pub from: String,
    pub to: String,
    pub hours: u32,
    pub id: Option<Uuid>,
    pub level: Option<&'static str>,
    pub lines: Vec<LogEntryView>,
}

impl LogSearchView {
    pub fn new(query: &LogQuery, hours: u32, lines: &[StoredLine]) -> Self {
        Self {
            from: timestamp(query.from),
            to: timestamp(query.to),
            hours,
            id: query.id,
            level: query.level.map(MinLevel::as_str),
            lines: lines.iter().map(LogEntryView::new).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d";

    #[test]
    fn ids_are_found_inside_text_once_and_only_in_the_hyphenated_form() {
        let mut ids = Vec::new();
        collect_ids(&format!("Some({ID}) and {ID}"), &mut ids);
        collect_ids(&ID.to_uppercase(), &mut ids);
        collect_ids(&ID.replace('-', ""), &mut ids);
        collect_ids(&format!("{{{ID}}}"), &mut ids);
        collect_ids(&format!("a{ID}"), &mut ids);
        assert_eq!(ids, [Uuid::parse_str(ID).unwrap_or_default()]);
    }

    #[test]
    fn a_line_keeps_a_bounded_number_of_ids() {
        let text: Vec<String> = (0..100u128)
            .map(|n| Uuid::from_u128(n + 1).to_string())
            .collect();
        let mut ids = Vec::new();
        collect_ids(&text.join(" "), &mut ids);
        assert_eq!(ids.len(), IDS_PER_LINE_MAX);
    }
}
