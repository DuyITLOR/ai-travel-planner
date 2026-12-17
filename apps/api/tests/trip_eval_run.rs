//! `trip_eval::run` end to end on the product owners' `data/` and the dev set's requests, with a
//! fake model (never a real one, never the network): the model's order is used, the 90 s deadline
//! of one request falls back to interests and still writes a valid plan, a garbage answer falls
//! back with its reason, a gateway error is retried only when retrying can help and never past the
//! ranking budget, and the tool log keeps the eval README's tool names and arguments.

use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use atp_api::{
    agent::llm::{ChatModel, Message, ModelFuture, Reply, ToolChoice},
    trip_eval::{
        self, RunOutput,
        data::Dataset,
        request::Request,
        rules,
        tools::{LogLine, MAX_TOOL_CALLS},
    },
};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn dataset() -> Dataset {
    Dataset::load(Path::new(&format!("{ROOT}/data"))).expect("data/ loads")
}

fn requests() -> Vec<Request> {
    let text = std::fs::read_to_string(format!("{ROOT}/eval/dev-set/requests.jsonl")).unwrap();
    let reqs: Vec<Request> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| Request::parse(l).unwrap())
        .collect();
    assert!(!reqs.is_empty());
    reqs
}

/// Answers every call after `delay` with `answer(prompt)`; records each call's prompt and timeout.
struct Fake {
    delay: Duration,
    answer: fn(&str) -> String,
    prompts: Mutex<Vec<String>>,
    timeouts: Mutex<Vec<Duration>>,
}

impl Fake {
    fn new(delay: Duration, answer: fn(&str) -> String) -> Self {
        Self {
            delay,
            answer,
            prompts: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
        }
    }

    fn timeouts(&self) -> Vec<Duration> {
        self.timeouts.lock().unwrap().clone()
    }

    fn prompts(&self) -> Vec<String> {
        self.prompts.lock().unwrap().clone()
    }
}

impl ChatModel for Fake {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        self.timeouts.lock().unwrap().push(timeout);
        let prompt = messages
            .iter()
            .find_map(|m| match m {
                Message::User(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.prompts.lock().unwrap().push(prompt.clone());
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            Ok(Reply {
                content: Some((self.answer)(&prompt)),
                tool_calls: vec![],
                usage: None,
            })
        })
    }
}

/// The candidate ids shown in the prompt, one `id | name | ...` line each, in the prompt's order.
fn candidates(prompt: &str) -> Vec<String> {
    prompt
        .split_once("Candidates:\n")
        .map(|(_, rest)| rest)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split(" | ").next())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// The model's choice: the candidates from last to first, so the order differs from interests.
fn model_order(prompt: &str) -> Vec<String> {
    candidates(prompt).into_iter().rev().take(40).collect()
}

fn answer_order(prompt: &str) -> String {
    json!({ "order": model_order(prompt) }).to_string()
}

fn answer_garbage(_: &str) -> String {
    "Sure! I would visit the museum first, then have lunch.".to_string()
}

/// What every run must hold, whoever ranked: the tool limit, the count, and the eval's rules.
fn assert_valid(out: &RunOutput, req: &Request, data: &Dataset) {
    assert!(!out.plan.stops.is_empty(), "{}: no stop", req.id);
    assert!(
        out.log.len() <= MAX_TOOL_CALLS,
        "{}: {} tool calls",
        req.id,
        out.log.len()
    );
    assert_eq!(out.plan.tool_calls, out.log.len(), "{}", req.id);
    assert_eq!(out.plan.request_id, req.id);
    assert!(
        out.violations.is_empty(),
        "{}: {:?}",
        req.id,
        out.violations
    );
    let again = rules::check(&out.plan.stops, req, data);
    assert!(again.is_empty(), "{}: {again:?}", req.id);
}

#[tokio::test]
async fn a_model_that_answers_an_order_ranks_the_places_and_the_plan_passes() {
    let data = dataset();
    let mut differs = 0;
    for req in requests() {
        let model = Fake::new(Duration::ZERO, answer_order);
        let out = trip_eval::run(&data, &req, Some(&model)).await;
        assert_eq!(out.fallback, None, "{}: ranked by interests", req.id);
        assert_eq!(model.timeouts().len(), 1, "{}: one ranking call", req.id);
        assert_valid(&out, &req, &data);

        // The scheduler weighs rank against waiting, so the first stop is one the model put first.
        let order = model_order(&model.prompts()[0]);
        let first = &out.plan.stops[0].place;
        assert!(
            order.contains(first),
            "{}: the first stop {first} is not one the model put first",
            req.id
        );
        let by_interests = trip_eval::run(&data, &req, None).await;
        if by_interests.plan.stops != out.plan.stops {
            differs += 1;
        }
    }
    assert!(
        differs > 0,
        "the model's order never changed a plan from the interests order"
    );
}

#[tokio::test]
async fn a_model_that_does_not_answer_before_the_deadline_falls_back_to_interests() {
    let data = dataset();
    let deadline = Duration::from_millis(300);
    for req in requests().into_iter().take(4) {
        // Answers a valid order, but only long after the deadline, and ignores its timeout.
        let model = Fake::new(Duration::from_secs(3), answer_order);
        let clock = Instant::now();
        let out = trip_eval::run_with(&data, &req, Some(&model), deadline).await;
        let took = clock.elapsed();

        assert!(
            took < deadline + Duration::from_millis(1500),
            "{}: the run took {took:?} with a {deadline:?} deadline",
            req.id
        );
        let why = out.fallback.clone().unwrap_or_default();
        assert!(
            why.starts_with("deadline"),
            "{}: fallback {:?}",
            req.id,
            out.fallback
        );
        assert!(
            !model.timeouts().is_empty(),
            "{}: the model was not asked",
            req.id
        );
        for t in model.timeouts() {
            assert!(
                t <= deadline,
                "{}: an attempt was given {t:?}, past the {deadline:?} deadline",
                req.id
            );
        }
        assert_valid(&out, &req, &data);
        let by_interests = trip_eval::run(&data, &req, None).await;
        assert_eq!(out.plan.stops, by_interests.plan.stops, "{}", req.id);
    }
}

#[tokio::test]
async fn the_attempts_of_a_full_run_are_bounded_by_the_model_timeout_and_the_deadline() {
    let data = dataset();
    let req = &requests()[0];
    let model = Fake::new(Duration::ZERO, answer_order);
    let out = trip_eval::run(&data, req, Some(&model)).await;
    assert_eq!(out.fallback, None);
    for t in model.timeouts() {
        assert!(t <= trip_eval::MODEL_TIMEOUT, "{t:?}");
        assert!(t <= trip_eval::RANK_BUDGET, "{t:?}");
        assert!(t <= trip_eval::RUN_DEADLINE, "{t:?}");
    }
}

#[tokio::test]
async fn a_model_that_answers_garbage_falls_back_with_the_reason() {
    let data = dataset();
    let req = &requests()[0];
    let model = Fake::new(Duration::ZERO, answer_garbage);
    let out = trip_eval::run(&data, req, Some(&model)).await;

    let why = out
        .fallback
        .clone()
        .expect("a garbage answer is a fallback");
    assert!(why.contains("order"), "fallback reason {why:?}");
    assert!(!why.starts_with("deadline"), "fallback reason {why:?}");
    assert_eq!(
        model.timeouts().len(),
        2,
        "one retry after a garbage answer"
    );
    assert_valid(&out, req, &data);
    let by_interests = trip_eval::run(&data, req, None).await;
    assert_eq!(out.plan.stops, by_interests.plan.stops);
}

/// The tool table of eval/README.md (*Tool-call log*): name, required and optional arguments.
fn readme_tools() -> HashMap<String, (BTreeSet<String>, BTreeSet<String>)> {
    let text = std::fs::read_to_string(format!("{ROOT}/eval/README.md")).unwrap();
    let section = text
        .split_once("### Tool-call log")
        .and_then(|(_, rest)| rest.split_once("## The rules"))
        .map(|(s, _)| s)
        .expect("the README has a tool-call log section");
    let ticked = |cell: &str| -> BTreeSet<String> {
        // `setting` (`indoor` or `outdoor`): what is in parentheses is a value, not an argument.
        let mut plain = String::new();
        let mut depth = 0;
        for c in cell.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ if depth == 0 => plain.push(c),
                _ => {}
            }
        }
        plain
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    };
    section
        .lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| {
            let cells: Vec<&str> = l.split('|').collect();
            let name = ticked(cells[1]).into_iter().next().unwrap();
            (name, (ticked(cells[2]), ticked(cells[3])))
        })
        .collect()
}

#[tokio::test]
async fn the_tool_log_uses_the_eval_readme_names_and_arguments() {
    let table = readme_tools();
    assert_eq!(table.len(), 7, "the README lists seven tools: {table:?}");
    let data = dataset();
    let mut used = BTreeSet::new();
    for req in requests() {
        let model = Fake::new(Duration::ZERO, answer_order);
        let out = trip_eval::run(&data, &req, Some(&model)).await;
        for (
            i,
            LogLine {
                request_id,
                seq,
                tool,
                args,
            },
        ) in out.log.iter().enumerate()
        {
            assert_eq!(request_id, &req.id);
            assert_eq!(*seq, i + 1, "{}: seq", req.id);
            let (required, optional) = table
                .get(*tool)
                .unwrap_or_else(|| panic!("{}: {tool} is not a tool of the README", req.id));
            let args = args
                .as_object()
                .unwrap_or_else(|| panic!("{}: {tool} args {args} are not an object", req.id));
            for r in required {
                assert!(args.contains_key(r), "{}: {tool} without {r}", req.id);
            }
            for (k, v) in args {
                assert!(
                    required.contains(k) || optional.contains(k),
                    "{}: {tool} has an argument {k} the README does not list",
                    req.id
                );
                if k == "stops" {
                    assert!(v.is_array(), "{}: {tool} stops {v}", req.id);
                } else {
                    assert!(v.is_string(), "{}: {tool} {k} {v}", req.id);
                }
            }
            used.insert(*tool);
        }
    }
    for t in [
        "get_profile",
        "search_places",
        "compute_cost",
        "validate_plan",
    ] {
        assert!(used.contains(t), "no run called {t}: {used:?}");
    }
}

/// Fails the first `fail` calls with `Unavailable("gateway answered <status>")`, a `503` unless
/// built with `refusing`, then answers an order.
struct Overloaded {
    fail: usize,
    status: &'static str,
    calls: Mutex<usize>,
}

impl Overloaded {
    fn new(fail: usize) -> Self {
        Self::refusing(fail, "503 Service Unavailable")
    }

    fn refusing(fail: usize, status: &'static str) -> Self {
        Self {
            fail,
            status,
            calls: Mutex::new(0),
        }
    }

    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

impl ChatModel for Overloaded {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        let n = {
            let mut c = self.calls.lock().unwrap();
            *c += 1;
            *c
        };
        let prompt = messages
            .iter()
            .find_map(|m| match m {
                Message::User(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let fail = n <= self.fail;
        let status = self.status;
        Box::pin(async move {
            if fail {
                return Err(atp_api::agent::llm::ModelError::Unavailable(format!(
                    "gateway answered {status}"
                )));
            }
            Ok(Reply {
                content: Some(answer_order(&prompt)),
                tool_calls: vec![],
                usage: None,
            })
        })
    }
}

#[tokio::test]
async fn two_503s_in_a_row_are_retried_and_the_model_still_ranks() {
    // PA#4: Gemini answered 503 to some ranking calls in CI; two attempts were not enough.
    let data = dataset();
    let req = &requests()[0];
    let model = Overloaded::new(2);
    let out = trip_eval::run(&data, req, Some(&model)).await;
    assert_eq!(model.calls(), 3);
    assert!(out.fallback.is_none(), "fell back: {:?}", out.fallback);
    assert_valid(&out, req, &data);
}

#[tokio::test]
async fn a_gateway_that_never_recovers_falls_back_after_the_last_attempt() {
    let data = dataset();
    let req = &requests()[0];
    let model = Overloaded::new(usize::MAX);
    let clock = Instant::now();
    let out = trip_eval::run(&data, req, Some(&model)).await;
    let took = clock.elapsed();
    assert_eq!(model.calls(), trip_eval::RANK_ATTEMPTS as usize);
    assert!(out.fallback.as_deref().unwrap_or("").contains("503"));
    // Only the pauses wait: 2 s, then 4 s.
    let pauses: Duration = (1..trip_eval::RANK_ATTEMPTS)
        .map(|a| trip_eval::RETRY_PAUSE * a)
        .sum();
    assert!(took >= pauses, "{took:?}");
    assert!(took < pauses + Duration::from_secs(2), "{took:?}");
    assert_valid(&out, req, &data);
}

#[tokio::test]
async fn a_gateway_that_refuses_the_request_falls_back_at_once() {
    // A 400, 401, 403 or 404 is answered the same every time: no pause, no second call.
    let data = dataset();
    let req = &requests()[0];
    for status in [
        "400 Bad Request",
        "401 Unauthorized",
        "403 Forbidden",
        "404 Not Found",
    ] {
        let model = Overloaded::refusing(usize::MAX, status);
        let clock = Instant::now();
        let out = trip_eval::run(&data, req, Some(&model)).await;
        let took = clock.elapsed();
        assert_eq!(model.calls(), 1, "{status}");
        assert!(took < Duration::from_secs(1), "{status}: {took:?}");
        let why = out.fallback.clone().unwrap_or_default();
        assert!(why.contains(&status[..3]), "{status}: fallback {why:?}");
        assert_valid(&out, req, &data);
    }
}

#[tokio::test]
async fn a_429_is_retried_like_a_503() {
    let data = dataset();
    let req = &requests()[0];
    let model = Overloaded::refusing(1, "429 Too Many Requests");
    let out = trip_eval::run(&data, req, Some(&model)).await;
    assert_eq!(model.calls(), 2);
    assert!(out.fallback.is_none(), "fell back: {:?}", out.fallback);
}

/// Waits out the whole timeout it is given, then fails as a timed-out call: the slowest gateway
/// that still honours its timeout.
struct TimesOut {
    timeouts: Mutex<Vec<Duration>>,
}

impl ChatModel for TimesOut {
    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        self.timeouts.lock().unwrap().push(timeout);
        Box::pin(async move {
            tokio::time::sleep(timeout).await;
            Err(atp_api::agent::llm::ModelError::Unavailable(
                "gateway unreachable: operation timed out".into(),
            ))
        })
    }
}

#[tokio::test]
async fn the_ranking_of_one_request_ends_within_its_budget_far_below_30_s() {
    // PA#4 criterion 2 bands the held-out p90 at 30 s. The worst gateway, one that lets every
    // attempt run out its timeout, must not hold a request near it.
    assert!(trip_eval::RANK_BUDGET <= Duration::from_secs(20));
    assert!(trip_eval::MODEL_TIMEOUT < trip_eval::RANK_BUDGET);
    let data = dataset();
    let req = &requests()[0];
    let model = TimesOut {
        timeouts: Mutex::new(Vec::new()),
    };
    let clock = Instant::now();
    let out = trip_eval::run(&data, req, Some(&model)).await;
    let took = clock.elapsed();
    assert!(
        took < trip_eval::RANK_BUDGET + Duration::from_secs(1),
        "the run took {took:?}, budget {:?}",
        trip_eval::RANK_BUDGET
    );
    let timeouts = model.timeouts.lock().unwrap().clone();
    assert!(timeouts.len() >= 2, "{timeouts:?}");
    for t in &timeouts {
        assert!(*t <= trip_eval::MODEL_TIMEOUT, "{t:?}");
    }
    assert!(out.fallback.is_some());
    assert_valid(&out, req, &data);
}
