//! The CLI's `search_places` narrows the candidates by the trip itself (the members' interests
//! from the request, the per-member budget, open on the date within the hours), so the ranking
//! prompt shows a short relevant list, never the whole place data. A fake model, no network.

use std::{path::Path, sync::Mutex, time::Duration};

use atp_api::{
    agent::llm::{ChatModel, Message, ModelFuture, Reply, ToolChoice},
    trip_eval::{
        self,
        data::Dataset,
        request::Request,
        rules,
        tools::{MAX_TOOL_CALLS, Tools},
    },
};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The most places one search answers, and the most one ranking prompt may list.
const MAX_SEARCH_RESULTS: usize = 30;
const MAX_IN_PROMPT: usize = 30;

fn dataset() -> Dataset {
    Dataset::load(Path::new(&format!("{ROOT}/data"))).expect("data/ loads")
}

fn requests() -> Vec<Request> {
    let text = std::fs::read_to_string(format!("{ROOT}/eval/dev-set/requests.jsonl")).unwrap();
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| Request::parse(l).unwrap())
        .collect()
}

/// Records the user prompt and answers the candidates it lists, last first.
struct Fake {
    prompts: Mutex<Vec<String>>,
}

fn listed(prompt: &str) -> Vec<String> {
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

impl ChatModel for Fake {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        let prompt = messages
            .iter()
            .find_map(|m| match m {
                Message::User(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.prompts.lock().unwrap().push(prompt.clone());
        Box::pin(async move {
            let order: Vec<String> = listed(&prompt).into_iter().rev().collect();
            Ok(Reply {
                content: Some(json!({ "order": order }).to_string()),
                tool_calls: vec![],
                usage: None,
            })
        })
    }
}

fn shared(data: &Dataset, id: &str, interests: &[String]) -> usize {
    data.place(id).map_or(0, |p| {
        p.interests.iter().filter(|c| interests.contains(c)).count()
    })
}

#[test]
fn a_search_answers_at_most_30_affordable_places_most_shared_interests_first() {
    let data = dataset();
    for req in requests() {
        let interests = req.all_interests();
        let limit = req.per_member_limit();
        let date = trip_eval::request::date_str(req.dates[0]);
        let mut tools = Tools::new(&data, &req);
        let found = tools.search_places(Some(&date));

        assert!(!found.is_empty(), "{}: nothing found", req.id);
        assert!(
            found.len() <= MAX_SEARCH_RESULTS && MAX_SEARCH_RESULTS <= MAX_IN_PROMPT,
            "{}: {} places",
            req.id,
            found.len()
        );
        for f in &found {
            assert!(
                f.cheapest_vnd <= limit,
                "{}: {} costs at least {} over {limit}",
                req.id,
                f.id,
                f.cheapest_vnd
            );
        }
        let counts: Vec<usize> = found
            .iter()
            .map(|f| shared(&data, &f.id, &interests))
            .collect();
        assert!(
            counts.windows(2).all(|w| w[0] >= w[1]),
            "{}: not most shared interests first: {counts:?}",
            req.id
        );
        assert!(counts[0] > 0, "{}: no place shares an interest", req.id);

        // A place left out never shares more interests than the last one kept.
        let kept: Vec<&str> = found.iter().map(|f| f.id.as_str()).collect();
        let last = *counts.last().unwrap();
        for p in &data.places {
            let open = data
                .open_periods(p, req.dates[0])
                .iter()
                .any(|&(o, c)| o < req.to && c > req.from);
            let cheapest = data.menu(&p.id).first().map(|m| m.price_vnd);
            if data.is_candidate(p)
                && open
                && cheapest.is_some_and(|c| c <= limit)
                && !kept.contains(&p.id.as_str())
                && found.len() == MAX_SEARCH_RESULTS
            {
                assert!(
                    shared(&data, &p.id, &interests) <= last,
                    "{}: {} left out but shares more interests",
                    req.id,
                    p.id
                );
            }
        }
        // The call is logged with the eval's arguments only: the date.
        assert_eq!(tools.log[0].args, json!({ "date": date }));
    }
}

#[tokio::test]
async fn the_ranking_prompt_lists_at_most_30_places_and_every_plan_still_passes() {
    let data = dataset();
    for req in requests() {
        let model = Fake {
            prompts: Mutex::new(Vec::new()),
        };
        let out = trip_eval::run(&data, &req, Some(&model)).await;
        assert_eq!(out.fallback, None, "{}", req.id);
        let prompts = model.prompts.lock().unwrap().clone();
        assert_eq!(prompts.len(), 1, "{}", req.id);
        let shown = listed(&prompts[0]);
        assert!(
            !shown.is_empty() && shown.len() <= MAX_IN_PROMPT,
            "{}: {} places in the prompt",
            req.id,
            shown.len()
        );

        assert!(!out.plan.stops.is_empty(), "{}: no stop", req.id);
        assert!(out.log.len() <= MAX_TOOL_CALLS, "{}", req.id);
        assert_eq!(out.plan.tool_calls, out.log.len(), "{}", req.id);
        assert!(
            out.violations.is_empty(),
            "{}: {:?}",
            req.id,
            out.violations
        );
        assert_eq!(
            rules::check(&out.plan.stops, &req, &data),
            vec![],
            "{}",
            req.id
        );
        for d in &req.dates {
            let day = trip_eval::request::date_str(*d);
            assert!(
                out.plan.stops.iter().any(|s| s.date == day),
                "{}: no stop on {day}",
                req.id
            );
        }

        let by_interests = trip_eval::run(&data, &req, None).await;
        assert!(by_interests.violations.is_empty(), "{}", req.id);
        assert!(!by_interests.plan.stops.is_empty(), "{}", req.id);
    }
}
