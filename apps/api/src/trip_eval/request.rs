//! One line of the eval's requests file (eval/README.md, *Requests*) and the plan line the CLI
//! answers with (*Plans*).

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, bail};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::agent::model::{format_hhmm, parse_day};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRequest {
    id: String,
    as_of: String,
    dates: Vec<String>,
    hours: RawHours,
    starting_point: String,
    budget: RawBudget,
    #[serde(default)]
    interests: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawHours {
    from: String,
    to: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum RawBudget {
    Individual { amount: i64 },
    Group { total: i64, members: Vec<RawMember> },
}

#[derive(Debug, Clone, Deserialize)]
struct RawMember {
    id: String,
    #[serde(default)]
    cap: Option<i64>,
}

/// How the request's money is limited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Budget {
    Individual { amount: i64 },
    Group { total: i64, caps: Vec<Option<i64>> },
}

#[derive(Debug, Clone)]
pub struct Request {
    pub id: String,
    pub as_of: NaiveDate,
    pub dates: Vec<NaiveDate>,
    /// Minutes since midnight; `to` may be 1440 (`24:00`).
    pub from: u32,
    pub to: u32,
    pub starting_point: String,
    pub budget: Budget,
    /// Member ids in the order of the request; `["me"]` for an individual budget.
    pub members: Vec<String>,
    pub interests: HashMap<String, Vec<String>>,
}

/// `HH:MM` as the eval reads it: 00:00–23:59, or `24:00`.
pub fn minutes(s: &str) -> Option<u32> {
    if s == "24:00" {
        return Some(24 * 60);
    }
    crate::agent::model::parse_hhmm(s)
}

pub fn hhmm(m: u32) -> String {
    if m >= 24 * 60 {
        "24:00".to_string()
    } else {
        format_hhmm(m)
    }
}

pub fn date_str(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

impl Request {
    pub fn parse(line: &str) -> anyhow::Result<Self> {
        let raw: RawRequest = serde_json::from_str(line).context("not a request")?;
        let day = |s: &str| parse_day(s).with_context(|| format!("{}: bad date {s:?}", raw.id));
        let dates = raw
            .dates
            .iter()
            .map(|d| day(d))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let (Some(from), Some(to)) = (minutes(&raw.hours.from), minutes(&raw.hours.to)) else {
            bail!("{}: bad hours", raw.id);
        };
        if dates.is_empty() || from >= to {
            bail!("{}: no dates, or hours.from is not before hours.to", raw.id);
        }
        let (budget, members) = match raw.budget {
            RawBudget::Individual { amount } => (Budget::Individual { amount }, vec!["me".into()]),
            RawBudget::Group { total, members } => (
                Budget::Group {
                    total,
                    caps: members.iter().map(|m| m.cap).collect(),
                },
                members.into_iter().map(|m| m.id).collect(),
            ),
        };
        Ok(Self {
            as_of: day(&raw.as_of)?,
            id: raw.id,
            dates,
            from,
            to,
            starting_point: raw.starting_point,
            budget,
            members,
            interests: raw.interests,
        })
    }

    /// The most one member may spend when everyone buys the same things: the individual
    /// amount; in a group, the lowest cap (eval/README.md, *Spending*) and the member's equal
    /// share of the total, whichever is lower.
    pub fn per_member_limit(&self) -> i64 {
        match &self.budget {
            Budget::Individual { amount } => *amount,
            Budget::Group { total, caps } => {
                let n = i64::try_from(self.members.len().max(1)).unwrap_or(i64::MAX);
                let share = total / n;
                caps.iter()
                    .flatten()
                    .copied()
                    .min()
                    .map_or(share, |c| c.min(share))
            }
        }
        .max(0)
    }

    /// Inside the 7-day forecast window that starts on `asOf`.
    pub fn in_forecast(&self, date: NaiveDate) -> bool {
        let offset = (date - self.as_of).num_days();
        (0..7).contains(&offset)
    }

    /// Every interest code of the group, each once, in the order first named.
    pub fn all_interests(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for m in &self.members {
            for code in self.interests.get(m).into_iter().flatten() {
                if !out.contains(code) {
                    out.push(code.clone());
                }
            }
        }
        out
    }
}

/// One stop of a plan. Every member has every item, one of each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stop {
    pub date: String,
    pub place: String,
    pub start: String,
    pub end: String,
    pub items: Vec<ItemChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemChoice {
    pub item: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanLine {
    pub request_id: String,
    pub stops: Vec<Stop>,
    pub per_person_cost: BTreeMap<String, i64>,
    pub tool_calls: usize,
    pub seconds: f64,
}
