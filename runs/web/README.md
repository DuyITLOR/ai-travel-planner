# Web agent runs, 15 Dec 2026

Two plans: a plan for one person (this folder) and a group plan with the rain rule running
([`group/`](group/), below).

One plan through the web agent's own code path (`POST /agent/suggest`, `POST /agent/schedule`, `GET
/agent/conversations/{id}` of `apps/api/src/routes/agent.rs` and `apps/api/src/agent/run.rs`) with the
real model, run **locally**, not on the deployment. `apps/api/src/bin/web_agent_live.rs` builds the same
router `main` serves and calls it over HTTP on `127.0.0.1`. The stores are the in-memory ones the contract
tests inject through `AppState`: the 150 places, menus and travel times of `data/`, an in-memory chat
history and an empty travel profile. The token is signed with a secret made up for the run. No database,
no Supabase, no deployment. Model: `gemini-3.5-flash-lite` through Google's OpenAI-compatible endpoint,
free tier (`LLM_GATEWAY_*` in `apps/api/.env`), with the planning step on (`AGENT_PLANNER` unset), as
deployed. Run on December 15, 2026 at 10:17 (UTC+7), with `AGENT_PROMPT_LOG` set.

The plan, as a user makes it in the web:

1. Suggest: `Thứ bảy 19/12/2026 đi 3 người, từ 9h tới 18h, mỗi người tối đa 400k, thích bảo tàng, cà phê
   và ăn vặt`. The agent offered 10 places.
2. Confirmation 1: keep the first six, pin the fifth (`p004`), drop the other four.
3. Schedule: the agent's answer, checked by the validator.

| File | What it is |
|---|---|
| `summary.json` | the numbers below, the selection, the stops, and the checks `pinnedInSchedule`, `droppedNotInSchedule`, `everyStopWasKept` |
| `conversation.json` | the conversation as `GET /agent/conversations/{id}` answers it: user text, `candidates`, `selection`, `schedule` |
| `prompt-log.jsonl` | every request sent to the model, one JSON line each (contract 4.9); 5 lines, no key, no header, no name, email or user id |

Result: `complete` `true`, 0 violations, `limitReached` `false`. 4 stops (`p004`, `p001`, `p091`,
`p126`): the pinned place is in the schedule and no dropped place is. 231,000 VND per person, 693,000 for
the 3, within the 400,000 per person.

| | Suggest turn | Schedule turn | Plan |
|---|---|---|---|
| Tool calls | 3 | 5 (3 run by the server when the turn opens) | 8 of 12 |
| Seconds (agent time) | 2.846 | 4.596 | 7.442 of 90 |
| `limitReached` | `false` | `false` | `false` |

Model calls: 5 (2 for suggest, 3 for schedule), all with `usage`. Tokens: 16,477 input + 1,181 output.
Wall time from the first request to the schedule: 8.0 s.

Cost of this plan at Google's listed price for `gemini-3.5-flash-lite` (US$0.30 per million input
tokens, US$2.50 per million output, as in AI-LOG): (16,477 × 0.30 + 1,181 × 2.50) / 10⁶ = (4,943.1 +
2,952.5) / 10⁶ ≈ **US$0.0079 per plan**, about 11 times a CLI plan (US$0.0007), because each of the 5
calls resends the prompt, the tool results and the history.

What it found: the first attempt of the same day ended the schedule turn with `agent-unavailable`: Gemini
answered `400` to the first model call, whose current turn held the 3 tool calls the server runs when a
schedule turn opens (they carry no signature of the model). A fixed user message now closes that turn
(contract 4.4 "Mở lượt 4.2"); this run is after that fix.

Limits of this run: one plan, one model, one day. The day is outside a live forecast (no weather source is
injected), so `get_weather` answers that there is no forecast and the rain rule does not run; the travel
profile is empty, so `get_profile` has no interests. Not a group plan (no `tripId`): the group plan with
the rain rule running is in `group/`.

## Group plan (`group/`)

The same binary with `--group`, run on December 15, 2026 at 10:45 (UTC+7), same model, planner on,
`AGENT_PROMPT_LOG` set. What it adds to the run above, all in memory:

- a trip of 3 members (the caller owns it, two others join with its invite), total `budgetVnd` 850,000,
  and each member's own cap and travel-profile interests: 350,000 (`history`, `cafe`), 300,000
  (`street_food`, `cafe`), 400,000 (`history`, `local_life`). The turns carry its `tripId`, so the server
  sets `people`, `groupBudgetVnd` and `memberCapsVnd` from the trip (contract agent.md 3 "Lượt có nhóm").
  The agent reads only the caller's profile, through `get_profile`, which the model did not call in this
  run; the other members' interests do not reach the model. No member name reaches it either.
- the forecast of `data/weather.json` (frozen Open-Meteo hourly rain), read as on 2026-12-15 09:00, so the
  trip day, Saturday 2026-12-19, is 4 days ahead and the rain rule runs. The file has hourly rain only:
  the weather code is one the api does not know (summary "Không rõ"), temperatures and rain amounts are
  `null`, and the days after its last day (2026-12-23 to 2026-12-28, 8 days ahead or more, where the rain
  rule never runs) are filled the same way, because the api keeps 14 days from today.

The plan:

1. Suggest: `Thứ bảy 19/12/2026 nhóm mình 3 người đi chơi từ 9h tới 18h, mỗi người tối đa 400k, thích
   bảo tàng, cà phê và ăn vặt`. The agent offered 9 places.
2. Confirmation 1: keep the first six, pin the fifth (`p091`, outdoors), drop the other three.
3. Schedule: the agent's answer, checked by the validator with the trip's limits and the forecast.

| File | What it is |
|---|---|
| `group/summary.json` | as above, plus the group (members, caps, interests, total), the request after the trip's limits, `ruleWarningCodes` and `everyStopHasAnItem` |
| `group/conversation.json` | the conversation; the `candidates` message carries the run's random `tripId` |
| `group/prompt-log.jsonl` | the 4 requests sent to the model; no key, no header, no name, email or user id |

Result: `complete` `true`, 0 violations, `limitReached` `false`, no rule warning. `get_weather` answered
for 2026-12-19 with `rainRuleApplies` `true`, a day maximum of 37% and no hour above 60%, so the outdoor
`p091` is checked (no `rain-unchecked`, which the run above has). 4 stops (`p001`, `p126`, `p091`,
`p002`), each with an item: the pinned place is in and no dropped place is. 231,000 VND per person,
693,000 for the 3: within the lowest cap (300,000, the per-person limit of the group) and the total
(850,000).

| | Suggest turn | Schedule turn | Plan |
|---|---|---|---|
| Tool calls | 3 (the planner's searches) | 4 (3 run by the server when the turn opens) | 7 of 12 |
| Seconds (agent time) | 4.261 | 2.616 | 6.877 of 90 |
| `limitReached` | `false` | `false` | `false` |

Model calls: 4 (2 for suggest, 2 for schedule), all with `usage`. Tokens: 12,244 input + 921 output.
Wall time: 7.5 s. Cost at the same price: (12,244 × 0.30 + 921 × 2.50) / 10⁶ = (3,673.2 + 2,302.5) / 10⁶
≈ **US$0.0060 per plan**, about 8.5 times a CLI plan.

What it found: the first two attempts never offered places. With a trip, the server sent two `system`
messages (the turn's prompt, then the group note); Gemini's OpenAI-compatible endpoint kept only the
last one, so the planning call had 159 input tokens instead of about 800, answered a whole itinerary
instead of the plan format twice, and the turn became a question. The deployment runs the same code on
Gemini, so a group plan there would stop the same way (not tried there). The leading system messages now
go as one (contract agent.md 4.9, commits `e6430c4`, `75ec4b2`, `1f9b0df`). The third attempt, after the fix, planned and searched, but the model's
answer became a question asking for the hours the message gave; the fourth is this run. The prompt log
holds only the committed attempt.

Limits: one group plan, one model, one day, the frozen forecast (no live weather), no Save into the trip.

```bash
rm -f runs/web/group/prompt-log.jsonl
LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/group/prompt-log.jsonl \
  cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- \
  --data data --out runs/web/group --group
```

## Command of the first run

```bash
rm -f runs/web/prompt-log.jsonl   # the prompt log is appended to
LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/prompt-log.jsonl \
  cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- \
  --data data --out runs/web
```

`pnpm test` never runs it: it is a binary, and every test uses a scripted model with no network.
