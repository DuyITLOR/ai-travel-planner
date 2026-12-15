//! Chạy agent từ dòng lệnh trên một file request của eval lớp, ghi `plans.jsonl` và
//! `tool-log.jsonl` đúng định dạng `eval/README.md`.
//!
//! ```text
//! cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin agent_eval -- \
//!   --data data --requests eval/dev-set/requests.jsonl --out runs/dev
//! node eval/eval.mjs --data data --requests eval/dev-set/requests.jsonl \
//!   --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl
//! ```
//!
//! Model: `LLM_GATEWAY_*` trong `apps/api/.env`, như api. `--no-model` (hoặc thiếu biến) thì
//! xếp hạng địa điểm theo sở thích, không gọi model. Model chỉ nhận mã sở thích và danh sách
//! địa điểm, không bao giờ tên hay email người dùng.
//!
//! `usage.jsonl`: mỗi request một dòng, số lần gọi model và token gateway báo trong `usage`
//! (`promptTokens`, `completionTokens`); `callsWithoutUsage` đếm câu trả lời không kèm `usage`.
//!
//! `AGENT_PROMPT_LOG=<file>`: mỗi request gửi tới model được nối vào file đó thành một dòng JSON
//! (`turn` là `eval`, `conversationId` là id của request), như api: docs/contract/agent.md mục 4.9.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use atp_api::{
    agent::{
        llm::{ChatModel, GatewayModel, Message, ModelFuture, ToolChoice},
        prompt_log::{Logged, PromptLog, TurnKind},
    },
    config::{LlmGatewayConfig, agent_prompt_log_from_env},
    trip_eval::{self, data::Dataset, request::Request},
};

/// The model the eval runs with, counting the tokens the gateway reports for each completion.
struct Counting {
    inner: Box<dyn ChatModel>,
    calls: AtomicU64,
    without_usage: AtomicU64,
    prompt: AtomicU64,
    completion: AtomicU64,
}

/// What one request used: the counters' difference across its run.
#[derive(Clone, Copy, Default)]
struct Spent {
    calls: u64,
    without_usage: u64,
    prompt: u64,
    completion: u64,
}

impl Counting {
    fn new(inner: Box<dyn ChatModel>) -> Self {
        Self {
            inner,
            calls: AtomicU64::new(0),
            without_usage: AtomicU64::new(0),
            prompt: AtomicU64::new(0),
            completion: AtomicU64::new(0),
        }
    }

    fn spent(&self) -> Spent {
        Spent {
            calls: self.calls.load(Ordering::Relaxed),
            without_usage: self.without_usage.load(Ordering::Relaxed),
            prompt: self.prompt.load(Ordering::Relaxed),
            completion: self.completion.load(Ordering::Relaxed),
        }
    }
}

impl Spent {
    fn since(self, before: Spent) -> Spent {
        Spent {
            calls: self.calls - before.calls,
            without_usage: self.without_usage - before.without_usage,
            prompt: self.prompt - before.prompt,
            completion: self.completion - before.completion,
        }
    }
}

impl ChatModel for Counting {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [serde_json::Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        Box::pin(async move {
            let reply = self.inner.complete(messages, tools, choice, timeout).await;
            self.calls.fetch_add(1, Ordering::Relaxed);
            match reply.as_ref().ok().and_then(|r| r.usage.as_ref()) {
                Some(u) => {
                    self.prompt.fetch_add(u.prompt_tokens, Ordering::Relaxed);
                    self.completion
                        .fetch_add(u.completion_tokens, Ordering::Relaxed);
                }
                None => {
                    self.without_usage.fetch_add(1, Ordering::Relaxed);
                }
            }
            reply
        })
    }
}

struct Args {
    data: PathBuf,
    requests: PathBuf,
    out: PathBuf,
    no_model: bool,
    /// Fail at once when `LLM_GATEWAY_*` is not set, instead of ranking by interests (CI's gate).
    require_model: bool,
    /// Seconds to wait between two requests, to stay under a free tier's requests per minute.
    /// Not part of any plan's `seconds`: the clock of a request starts after the pause.
    pace: Duration,
}

const USAGE: &str = "usage: agent_eval [--data DIR] [--requests FILE] [--out DIR] [--no-model] \
[--require-model] [--pace SECONDS]";

fn parse_args(raw: impl IntoIterator<Item = String>) -> anyhow::Result<Args> {
    let mut a = Args {
        data: "../../data".into(),
        requests: "../../eval/dev-set/requests.jsonl".into(),
        out: "../../runs/dev".into(),
        no_model: false,
        require_model: false,
        pace: Duration::ZERO,
    };
    let mut it = raw.into_iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--data" => a.data = value()?.into(),
            "--requests" => a.requests = value()?.into(),
            "--out" => a.out = value()?.into(),
            "--no-model" => a.no_model = true,
            "--require-model" => a.require_model = true,
            "--pace" => {
                let v = value()?;
                let secs: f64 = v
                    .parse()
                    .ok()
                    .filter(|s: &f64| s.is_finite() && (0.0..=120.0).contains(s))
                    .with_context(|| format!("--pace {v:?}: seconds between 0 and 120"))?;
                a.pace = Duration::from_secs_f64(secs);
            }
            other => bail!("unknown option {other}\n{USAGE}"),
        }
    }
    if a.no_model && a.require_model {
        bail!("--no-model and --require-model cannot both be given\n{USAGE}");
    }
    Ok(a)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Run from apps/api the `.env` is found directly; run from the repo root it is apps/api/.env.
    if dotenvy::dotenv().is_err() {
        dotenvy::from_path("apps/api/.env").ok();
    }
    // reqwest is built without a default TLS provider; a second install is a no-op error.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args = parse_args(std::env::args().skip(1))?;

    let data = Dataset::load(&args.data)?;
    let text = fs::read_to_string(&args.requests)
        .with_context(|| format!("reading {}", args.requests.display()))?;
    let requests = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(Request::parse)
        .collect::<anyhow::Result<Vec<_>>>()?;

    let model: Option<Counting> = match (args.no_model, LlmGatewayConfig::from_env()) {
        (false, Some(cfg)) => {
            eprintln!("model: {}", cfg.model);
            Some(Counting::new(Box::new(GatewayModel::from_config(&cfg)?)))
        }
        (false, None) if args.require_model => {
            bail!(
                "--require-model: LLM_GATEWAY_BASE_URL, LLM_GATEWAY_API_KEY and LLM_GATEWAY_MODEL must be set"
            )
        }
        (false, None) => {
            eprintln!("LLM_GATEWAY_* is not set: ranking by interests only");
            None
        }
        (true, _) => None,
    };

    // docs/contract/agent.md section 4.9: what the model gets, one JSON line per request.
    let prompt_log = agent_prompt_log_from_env().map(|path| {
        eprintln!(
            "AGENT_PROMPT_LOG: model requests are appended to {}",
            path.display()
        );
        PromptLog::new(path)
    });

    fs::create_dir_all(&args.out).with_context(|| format!("creating {}", args.out.display()))?;
    let mut plans = fs::File::create(args.out.join("plans.jsonl"))?;
    let mut log = fs::File::create(args.out.join("tool-log.jsonl"))?;
    let mut usage = fs::File::create(args.out.join("usage.jsonl"))?;
    let mut total = Spent::default();

    let mut failed = 0;
    for (i, req) in requests.iter().enumerate() {
        if i > 0 && !args.pace.is_zero() {
            tokio::time::sleep(args.pace).await;
        }
        let clock = Instant::now();
        let before = model.as_ref().map(Counting::spent).unwrap_or_default();
        let logged = model
            .as_ref()
            .map(|m| Logged::new(m, prompt_log.as_ref(), TurnKind::Eval, req.id.clone()));
        let mut run =
            trip_eval::run(&data, req, logged.as_ref().map(|m| m as &dyn ChatModel)).await;
        let spent = model
            .as_ref()
            .map(|m| m.spent().since(before))
            .unwrap_or_default();
        total = Spent {
            calls: total.calls + spent.calls,
            without_usage: total.without_usage + spent.without_usage,
            prompt: total.prompt + spent.prompt,
            completion: total.completion + spent.completion,
        };
        writeln!(
            usage,
            "{}",
            serde_json::json!({
                "requestId": req.id,
                "modelCalls": spent.calls,
                "callsWithoutUsage": spent.without_usage,
                "promptTokens": spent.prompt,
                "completionTokens": spent.completion,
            })
        )?;
        run.plan.seconds = (clock.elapsed().as_secs_f64() * 10.0).ceil() / 10.0;

        writeln!(plans, "{}", serde_json::to_string(&run.plan)?)?;
        for line in &run.log {
            writeln!(log, "{}", serde_json::to_string(line)?)?;
        }
        let ranked_by = match &run.fallback {
            None => "model".to_string(),
            Some(why) => format!("interests ({why})"),
        };
        eprintln!(
            "{}: {} stops, {} tool calls, {:.1} s, ranked by {ranked_by}, {} violation(s), {} model call(s), {} + {} tokens",
            req.id,
            run.plan.stops.len(),
            run.plan.tool_calls,
            run.plan.seconds,
            run.violations.len(),
            spent.calls,
            spent.prompt,
            spent.completion
        );
        for v in &run.violations {
            eprintln!("  [{}] {}", v.rule, v.message);
        }
        if !run.violations.is_empty() {
            failed += 1;
        }
    }
    eprintln!(
        "{} plan(s) written to {}, {failed} with violations",
        requests.len(),
        args.out.display()
    );
    eprintln!(
        "model: {} call(s), {} without usage, {} prompt + {} completion tokens",
        total.calls, total.without_usage, total.prompt, total.completion
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> anyhow::Result<Args> {
        parse_args(args.iter().map(|s| (*s).to_string()))
    }

    #[test]
    fn pace_and_require_model_are_read() {
        let a = parse(&["--require-model", "--pace", "4.5", "--out", "x"]).unwrap();
        assert!(a.require_model && !a.no_model);
        assert_eq!(a.pace, Duration::from_millis(4500));
        assert_eq!(a.out, PathBuf::from("x"));
        let d = parse(&[]).unwrap();
        assert!(!d.require_model);
        assert_eq!(d.pace, Duration::ZERO);
    }

    #[test]
    fn a_bad_pace_or_both_model_flags_are_refused() {
        for bad in [
            &["--pace", "-1"][..],
            &["--pace", "abc"],
            &["--pace", "121"],
            &["--pace", "NaN"],
            &["--pace"],
            &["--no-model", "--require-model"],
            &["--bogus"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
