# PA#3 — Prototype with the LLM feature running

Team: 23127178 Lê Nhựt Duy · 23127334 Nguyễn Thành Dâng · 23127344 Trương Thành Đạt
Submitted tag: `pa3`

## Links

| What                     | Link                                                                                                                                                                                                                                                                                                                                     |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository (public)      | https://github.com/DuyITLOR/ai-travel-planner                                                                                                                                                                                                                                                                                            |
| Deployment               | https://ai-travel-planner.duyitlor.dev (same build: https://ai-travel-planner.139-99-43-0.sslip.io)                                                                                                                                                                                                                                      |
| Agent CLI eval, dev set  | [`runs/dev/`](runs/dev/), the run of December 15, 2026 on `gemini-3.5-flash-lite`: `plans.jsonl`, `tool-log.jsonl`, `usage.jsonl`, `prompt-log.jsonl`, `eval-report.txt` (ends in `PASS`), `eval-summary.json`                                                                                                                           |
| Web agent, real model    | [`runs/web/`](runs/web/), two plans through the web agent's routes on `gemini-3.5-flash-lite`, run locally with in-memory stores (not on the deployment), December 15, 2026: one person (`runs/web/`) and a group of 3 with the rain rule running (`runs/web/group/`), each with `summary.json`, `conversation.json`, `prompt-log.jsonl` |
| Pull requests            | `git log --first-parent main`: every change reached `main` as a merge commit of a PR with the four required checks green                                                                                                                                                                                                                 |
| CI run for the tag `pa3` | https://github.com/DuyITLOR/ai-travel-planner/actions/workflows/ci.yml?query=branch%3Apa3                                                                                                                                                                                                                                                |
| Video, under 5 minutes   | https://youtu.be/m0mbIMhshPc (4:00, on the deployment: search, the group, the agent, both confirmations, Save)                                                                                                                                                                                                                           |
| Test accounts            | [below](#test-accounts): four members of one group, password `123456`                                                                                                                                                                                                                                                                    |

## Test accounts

Four accounts in one group on the deployment, made only for grading: no real data, small caps.
Sign in at https://ai-travel-planner.duyitlor.dev/sign-in with the email and the password `123456`.

| Email                     | Role in the group "Nhóm chấm điểm PA3" | Cap (VND) |
| ------------------------- | -------------------------------------- | --------- |
| `pa3.member1@example.com` | owner                                  | 300,000   |
| `pa3.member2@example.com` | member                                 | 250,000   |
| `pa3.member3@example.com` | member                                 | 200,000   |
| `pa3.member4@example.com` | member                                 | 150,000   |

The group's total is 1,000,000 VND, so the lowest cap (150,000) binds every member. To see criteria 1,
3 and 4 end to end: sign in as `pa3.member1`, open `/itinerary`, choose "Cả nhóm" and the group, let the
agent score, keep or drop places (confirmation 1), then review and press Save (confirmation 2). The other
three accounts then see the plan under `/trips`. A plan whose cost per person is over 150,000 VND is
refused with `422 plan-rejected` and never reaches the group.

The deployed agent calls the model named by `LLM_GATEWAY_MODEL` in the server's environment, set to
`gemini-3.5-flash-lite` on Google's free tier, the model of the committed dev run (`gemini-3.5-flash`
answered `503` on every try on the evening of December 14). The free tier allows a small number of
requests per day. When the quota is spent the page says "Agent đang tạm nghỉ"; the video shows a full run.

The group has exactly these four members. An earlier test group, "Ngao du bốn phương", also holds a
teammate's own account with a cap of 1,000 VND, and v1 has no way to leave a group, so use "Nhóm chấm
điểm PA3". The video saves a plan into "Nhóm chấm điểm PA3" and shows it on the group's page.

## Where each criterion lives

| #   | Criterion                                 | Where                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Search and groups on the deployment       | Search: `/explore` (filters, map, place pages, notebook). Groups: `/trips` ([`docs/contract/trips.md`](docs/contract/trips.md)): a total budget, a cap each member sets for themselves, 7-day invite links, at most 8 members. RLS in [`supabase/migrations/*_create_trips.sql`](supabase/migrations/) and [`*_trips_invite_set_by_database.sql`](supabase/migrations/)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 2   | The agent works through 7 tools           | [`apps/api/src/agent/`](apps/api/src/agent/): `get_profile`, `search_places`, `get_menu`, `get_travel_time`, `get_weather`, `compute_cost`, `validate_plan` ([`docs/contract/agent.md`](docs/contract/agent.md)). Limits in [`agent/run.rs`](apps/api/src/agent/run.rs): `MAX_TOOL_CALLS = 12`, `DEADLINE = 90 s`, `REPAIR_ROUNDS = 2`, shared by all turns of one plan, so one plan on the web uses at most 12 tool calls and 90 s: its `/agent/suggest` turns (question turns and failed turns included; each message stores the tool calls and seconds it used) share at most 7 calls and 65 s, and 5 calls and 25 s are always kept for `/agent/schedule`, which the server builds by code when too little is left; the server's own calls (the planner's searches and the schedule's seeded `get_menu`, `get_travel_time`, `get_weather`) count toward the 12. A new plan starts after a schedule, after an offer (a new request replaces it) or after the fixed reply that says the suggest share is spent, so a chat never gets stuck; one turn runs per conversation at a time (`409 turn-in-progress`). A limit actually hit (a refused tool call, the deadline, the repair rounds, a code-built schedule) shows a red warning (`limitReached`) on the candidates and on the schedule; using exactly the calls allowed and answering does not. For a group (`tripId`) the people, total and caps come from the trip, and a request can only tighten them. What reaches the model has no name, email or user id (agent.md 4.9, with the opt-in `AGENT_PROMPT_LOG`; the committed CLI run's log of every request sent to the model is [`runs/dev/prompt-log.jsonl`](runs/dev/prompt-log.jsonl), and the web agent's, run locally, is [`runs/web/prompt-log.jsonl`](runs/web/prompt-log.jsonl)) |
| 3   | Two confirmations before anything is kept | The six steps of `/itinerary`: the user confirms the places the agent scored (step 3 "Chọn điểm"), then reviews the checked schedule and presses Save (step 6 "Xem lại và lưu"). The offer has at least 8 places when the data has them (the server tops it up, marked "Server thêm"). Nothing reaches a group without that Save, and a save into a group needs an `Idempotency-Key`, so pressing it twice makes one plan: see "Saving into a group" below. Save also rechecks the pins, read from the server's chat history, of the plan's conversation and of each day's (`days[].conversationId`, a multi-day trip has one chat per day): a pinned place missing is `pinned-missing`, `422`, nothing stored. A plan with no conversation (made by hand) has no pins by definition (itineraries.md 3.2)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 4   | Backend validator                         | [`apps/api/src/agent/validator.rs`](apps/api/src/agent/validator.rs), run by the agent (`validate_plan`), by `POST /itineraries/check`, and again on every save and read ([`docs/contract/itineraries.md`](docs/contract/itineraries.md)): `outside-opening-hours`, `overlap`, `travel-too-long`, `rain-outdoor`, `over-budget` / `over-group-budget` (plus `outside-trip-window`, `unknown-place`, `unknown-item`); on Save also `no-item` (a stop with no item, as the eval's `NO_ITEM`; the agent gives such a stop the place's cheapest item, the manual editor asks for one) and `pinned-missing`. A day without a forecast gives a `rain-unchecked` warning for each outdoor stop instead of passing silently. The PA#2 `POST /plans/{planId}/save` is retired (`410`), so `POST /itineraries` is the only Save                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 5   | Agent CLI and the committed eval run      | [`apps/api/src/bin/agent_eval.rs`](apps/api/src/bin/agent_eval.rs) on [`eval/dev-set/`](eval/dev-set/) with the unmodified [`eval/eval.mjs`](eval/eval.mjs); result in [`runs/dev/`](runs/dev/) (December 15, 2026, `gemini-3.5-flash-lite`: `PASS`, p90 5.1 s)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 6   | Tests first, one part per commit          | Contract commit, then code with its tests, per feature; see "History" below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 7   | AI-LOG                                    | [`AI-LOG.md`](AI-LOG.md), PA#3 entries from 2026-12-09                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

## Saving into a group

The rubric's hard rule is that a schedule never reaches a group without Save. That rule is in the
server, not only in the screen:

- A schedule reaches a group only through `POST` or `PUT /itineraries` with `tripId`
  ([`docs/contract/itineraries.md`](docs/contract/itineraries.md) section 3.2 "Lưu vào nhóm"). The
  agent itself never writes to a group: its turn ends with a draft the user reviews.
- The request must carry an `Idempotency-Key` (`400 idempotency-key-missing` otherwise): the same key
  and body return the plan already saved. The caller must be a member of that trip (`404 trip-not-found`
  otherwise), checked before any replay. Before the rules run, the
  server replaces `people`, `groupBudgetVnd` and `memberCapsVnd` with the trip's own member count,
  total and caps, whatever the client sent. The lowest cap binds every member; the total holds for
  the whole group. A plan that breaks a rule is `422 plan-rejected` and nothing is stored.
- Members read a group's schedules (`GET /trips/{tripId}/itineraries`, `GET /itineraries/{id}` with
  `mine: false`); only the member who saved one edits or deletes it.
- A change to the trip is a change to its plans: every read reruns the rules with the trip as it is
  now, so a lower total, a lower cap or a new member shows up as a violation until the plan is saved
  again.
- The database enforces the same: the insert and update policies of
  [`*_itineraries_in_trips.sql`](supabase/migrations/) refuse a trip the caller is not in, members read
  through their own select policy, and only the author's row can change.

Tests: [`apps/api/tests/itineraries_in_trips_contract.rs`](apps/api/tests/itineraries_in_trips_contract.rs)
(21 cases, including a rejected plan that never reaches the group and the lowest cap of another member
binding the author), [`supabase/tests/database/itineraries_in_trips.test.sql`](supabase/tests/database/itineraries_in_trips.test.sql)
(pgTAP, 11 cases on the policies).

## Eval result

`node eval/eval.mjs` on the committed run of December 15, 2026 (12 dev-set requests, the product owners' `data/` and the dev
set's frozen weather):

| Measure                               | Result         | Bar    |
| ------------------------------------- | -------------- | ------ |
| Plans over a cap or the group total   | 0              | 0      |
| Plans with any violation              | 0              | 0      |
| Tool calls with the correct structure | 75 / 75 (100%) | ≥ 80%  |
| Time for one plan, p90                | 5.1 s          | < 60 s |
| Slowest plan                          | 7.4 s          | ≤ 90 s |
| Most tool calls in one plan           | 10             | ≤ 12   |

The CLI uses the fallback architecture of the brief (section 5): code calls the tools in a fixed
order, the model (`gemini-3.5-flash-lite` through Google's OpenAI-compatible endpoint, free tier) only
ranks the candidate places, and a greedy scheduler places the times. The model reads the places only
as `search_places` answered them: at most 30, open that day within the hours, with a cheapest item
within the per-member budget, most interests shared with the members first (`docs/contract/agent.md`
4.9); the run of December 14 listed 131 to 149 of the 150 places in each prompt. All 12 plans were
ranked by the model, one model call each. The run was made with `AGENT_PROMPT_LOG` set, so
[`runs/dev/prompt-log.jsonl`](runs/dev/prompt-log.jsonl) holds every request sent to the model (12
lines, 30 places each, no key, no header, no name or email). We used `gemini-3.5-flash-lite` because
on December 14 the team's first key got `429` on all 24 calls (its Google project shows "Free tier unavailable") and, with a
second key, `gemini-3.5-flash` answered `503` (high demand) on every try. This run replaces the run of
December 14 (which had replaced that of December 10). `eval-report.txt` was produced in a
`node:22-alpine` container with the repository at `/repo`, so its header shows `/repo/...` paths
rather than a local folder. `--no-model` ranks by shared interests without a model and also passes.

## Data, tokens and price

**Data version.** The run uses the product owners' [`data/`](data/) as checked on November 24, 2026
([`data/README.md`](data/README.md)). Between November 27 and December 9 only the `images` of
`places.json` changed, which the eval does not read ([`eval/README.md`](eval/README.md)). The checker
is the version of December 10, 2026, and the weather is the dev set's frozen `weather.json`. Nothing in
`data/`, `eval/dev-set/` or `eval/eval.mjs` changed after the committed run (the run of December 15, 2026).

**Tokens for one plan.** [`agent_eval`](apps/api/src/bin/agent_eval.rs) counts the `usage` the gateway
returns for each model call and writes it to `usage.jsonl`. The model is called once per plan, to rank
the candidate places, and once more only if the first answer fails. The committed run of December 15,
2026 ([`runs/dev/usage.jsonl`](runs/dev/usage.jsonl)):

| Model                            | Plans with a model answer | Input tokens, mean (range) | Output tokens, mean (range) |
| -------------------------------- | ------------------------- | -------------------------- | --------------------------- |
| `gemini-3.5-flash-lite` (Google) | 12 of 12                  | 1,257 (1,179 to 1,371)     | 130 (63 to 183)             |

That is 12 model calls, none without usage, and 15,088 prompt + 1,554 completion tokens in all. The
run of December 14, whose prompts still listed nearly all 150 places, took 5,222 input (4,806 to
5,507) and 155 output tokens per plan on the same model. Earlier, on December 13, 2026, with the long
prompt, the same 12 requests were measured on two other models ([`runs/tokens/`](runs/tokens/)):

| Model                       | Plans with a model answer | Input tokens, mean (range) | Output tokens, mean (range) |
| --------------------------- | ------------------------- | -------------------------- | --------------------------- |
| `gemini-3.5-flash` (Google) | 3 of 12                   | 5,078 (4,806 to 5,275)     | 239 (231 to 243)            |
| `qwen3.6-27b` (self-hosted) | 12 of 12                  | 4,994 (4,602 to 5,265)     | 257 (157 to 333)            |

During that `gemini-3.5-flash` run Google answered 503 (high demand), 429 or timed out for 9 of the 12
requests; those plans fell back to ranking by interests, so that run was not committed. With the
whole place list in the prompt all three models took about 5,000 input tokens per plan; with at most
30 places, about 1,250.

**Price.** The committed run's model, `gemini-3.5-flash-lite`, at Google's price of US$0.30 per 1M
input tokens and US$2.50 per 1M output tokens: one plan costs (1,257 × 0.30 + 130 × 2.50) / 10⁶ =
(377.1 + 325.0) / 10⁶ ≈ **US$0.0007**, and the 12-request dev set (15,088 × 0.30 + 1,554 × 2.50) / 10⁶
≈ US$0.0084. The run of December 14 cost about US$0.0020 per plan (5,222 × 0.30 + 155 × 2.50, divided
by 10⁶). The December 13
measurement on `gemini-3.5-flash`, at US$1.50 per 1M input and US$9 per 1M output (rates listed by
third-party price trackers on December 9, 2026; Google's own pricing page no longer lists this model),
gives about US$0.0098 per plan (5,078 × 1.50 + 239 × 9, divided by 10⁶) and about US$0.12 for the dev
set. The self-hosted Qwen costs nothing per token. The CLI stops waiting for the model at 90 s for one
request and then ranks by interests.

**The web agent.** The agent of the web app calls the tools itself over several model calls, so one of
its plans uses more tokens. We measured one plan of it with the real model, **locally, not on the
deployment**: [`web_agent_live`](apps/api/src/bin/web_agent_live.rs) serves the same router as the api
with the in-memory stores of the contract tests and the 150 places of `data/`, then runs a suggest turn,
confirmation 1 (six places kept, one pinned, four dropped) and the schedule turn over HTTP
([`runs/web/`](runs/web/README.md), December 15, 2026, `gemini-3.5-flash-lite`). The plan used 5 model
calls, 8 of its 12 tool calls and 7.4 of its 90 s, `limitReached` `false`; the schedule passed every rule
with the pinned place in it and no dropped place. Tokens: 16,477 input + 1,181 output, so one web plan
costs (16,477 × 0.30 + 1,181 × 2.50) / 10⁶ = (4,943.1 + 2,952.5) / 10⁶ ≈ **US$0.0079**, about 11 times a
CLI plan. Its first attempt found a bug: Gemini answered `400` to every schedule turn, because the turn
ended with tool calls the server made (no model signature); a fixed user message now closes them
(contract agent.md 4.4 "Mở lượt 4.2", commits `3c2f909`, `7a61809`, `88cee17`). The deployment gets that
fix only when it is redeployed.

A second run measured a **group plan** ([`runs/web/group/`](runs/web/README.md#group-plan-group), same
day and model, `web_agent_live --group`): a trip of 3 members in the in-memory trip store, each with a
cap (350,000, 300,000, 400,000) and travel-profile interests, a total of 850,000, and the frozen forecast
of `data/weather.json` read on December 15 so the trip day (December 19) is inside the rain rule's 7
days. 4 model calls, 7 of 12 tool calls, 6.9 of 90 s, `limitReached` `false`; the schedule passed every
rule with the group's limits (231,000 per person against the lowest cap of 300,000, 693,000 against
850,000), the rain rule ran (`rainRuleApplies` `true`, no hour above 60%, no `rain-unchecked`), every stop
has an item. Tokens: 12,244 input + 921 output, so (12,244 × 0.30 + 921 × 2.50) / 10⁶ = (3,673.2 +
2,302.5) / 10⁶ ≈ **US$0.0060**. Its first attempts found a bug: with a trip the server sent two system
messages, Gemini kept only the group note, and the turn became a question; the leading system messages
now go as one (agent.md 4.9, `e6430c4`, `75ec4b2`, `1f9b0df`), not on the deployment until it is
redeployed.

## History

- Contracts first: each feature's `docs/contract/*.md` change is its own commit before the handler
  (for groups: `trips.md`; for saving into a group: the `itineraries.md` commit before the database,
  api and web commits).
- Tests come with the code they cover, in the same commit, or in the commit before it. From December
  13 each fix is its own PR in three commits: contract, a test commit that fails without the code, then
  the code (PRs #43, #45 to #48, #52 to #58, #60 and #61).
- One commit breaks the rule: `ca377c0` (December 10) raised the agent's limit from 90 s to 300 s and
  changed the test's expected value in the same commit. `98315d8` put 90 s back; we did not rewrite
  that history.
- No branch was rebased or force-pushed after it was pushed; branches took `main` in by merge.

## How to re-run

```bash
git clone https://github.com/DuyITLOR/ai-travel-planner && cd ai-travel-planner
git checkout pa3
pnpm install --frozen-lockfile  # Node 20, pnpm 10, rustup
# pnpm install fetches no Rust: install the toolchain of apps/api/rust-toolchain.toml (1.100.0)
# and the crates now, then the four checks also run with the network off
(cd apps/api && rustup toolchain install)  # or: rustup toolchain install 1.100.0 --profile minimal -c clippy,rustfmt
cargo fetch --locked --manifest-path apps/api/Cargo.toml
pnpm lint && pnpm format:check && pnpm typecheck && pnpm test
# the agent on a data folder and a requests file (writes plans.jsonl, tool-log.jsonl, usage.jsonl);
# the model comes from LLM_GATEWAY_* (apps/api/.env), --no-model ranks by interests without one:
cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin agent_eval -- \
  --data data --requests eval/dev-set/requests.jsonl --out runs/dev
# the committed eval run (no model call):
node eval/eval.mjs --data data --requests eval/dev-set/requests.jsonl \
  --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl
# database policies (local Supabase):
supabase start && supabase test db
```
