# Web agent run, 15 Dec 2026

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
profile is empty, so `get_profile` has no interests. Not a group plan (no `tripId`).

```bash
rm -f runs/web/prompt-log.jsonl   # the prompt log is appended to
LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/prompt-log.jsonl \
  cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- \
  --data data --out runs/web
```

`pnpm test` never runs it: it is a binary, and every test uses a scripted model with no network.
