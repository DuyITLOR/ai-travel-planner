//! Chạy agent từ dòng lệnh trên một file request của eval lớp, ghi `plans.jsonl` và
//! `tool-log.jsonl` đúng định dạng `eval/README.md`.
//!
//! ```text
//! cd apps/api
//! cargo run --release --bin agent_eval -- \
//!   --data ../../data --requests ../../eval/dev-set/requests.jsonl --out ../../runs/dev
//! node ../../eval/eval.mjs --data ../../data --requests ../../eval/dev-set/requests.jsonl \
//!   --plans ../../runs/dev/plans.jsonl --tools ../../runs/dev/tool-log.jsonl
//! ```
//!
//! Model: `LLM_GATEWAY_*` trong `apps/api/.env`, như api. `--no-model` (hoặc thiếu biến) thì
//! xếp hạng địa điểm theo sở thích, không gọi model. Model chỉ nhận mã sở thích và danh sách
//! địa điểm, không bao giờ tên hay email người dùng.

use std::{fs, io::Write, path::PathBuf, time::Instant};

use anyhow::{Context, bail};
use atp_api::{
    agent::llm::{ChatModel, GatewayModel},
    config::LlmGatewayConfig,
    trip_eval::{self, data::Dataset, request::Request},
};

struct Args {
    data: PathBuf,
    requests: PathBuf,
    out: PathBuf,
    no_model: bool,
}

fn args() -> anyhow::Result<Args> {
    let mut a = Args {
        data: "../../data".into(),
        requests: "../../eval/dev-set/requests.jsonl".into(),
        out: "../../runs/dev".into(),
        no_model: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--data" => a.data = value()?.into(),
            "--requests" => a.requests = value()?.into(),
            "--out" => a.out = value()?.into(),
            "--no-model" => a.no_model = true,
            other => bail!(
                "unknown option {other}\nusage: agent_eval [--data DIR] [--requests FILE] [--out DIR] [--no-model]"
            ),
        }
    }
    Ok(a)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    // reqwest is built without a default TLS provider; a second install is a no-op error.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args = args()?;

    let data = Dataset::load(&args.data)?;
    let text = fs::read_to_string(&args.requests)
        .with_context(|| format!("reading {}", args.requests.display()))?;
    let requests = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(Request::parse)
        .collect::<anyhow::Result<Vec<_>>>()?;

    let model: Option<Box<dyn ChatModel>> = match (args.no_model, LlmGatewayConfig::from_env()) {
        (false, Some(cfg)) => {
            eprintln!("model: {}", cfg.model);
            Some(Box::new(GatewayModel::from_config(&cfg)?))
        }
        (false, None) => {
            eprintln!("LLM_GATEWAY_* is not set: ranking by interests only");
            None
        }
        (true, _) => None,
    };

    fs::create_dir_all(&args.out).with_context(|| format!("creating {}", args.out.display()))?;
    let mut plans = fs::File::create(args.out.join("plans.jsonl"))?;
    let mut log = fs::File::create(args.out.join("tool-log.jsonl"))?;

    let mut failed = 0;
    for req in &requests {
        let clock = Instant::now();
        let mut run = trip_eval::run(&data, req, model.as_deref()).await;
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
            "{}: {} stops, {} tool calls, {:.1} s, ranked by {ranked_by}, {} violation(s)",
            req.id,
            run.plan.stops.len(),
            run.plan.tool_calls,
            run.plan.seconds,
            run.violations.len()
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
    Ok(())
}
