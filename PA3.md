# PA#3 — Prototype with the LLM feature running

Team: 23127178 Lê Nhựt Duy · 23127334 Nguyễn Thành Dâng · 23127344 Trương Thành Đạt
Submitted tag: `pa3`

## Links

| What                     | Link                                                                                                                     |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| Repository (public)      | https://github.com/DuyITLOR/ai-travel-planner                                                                            |
| Deployment               | https://ai-travel-planner.duyitlor.dev (same build: https://ai-travel-planner.139-99-43-0.sslip.io)                      |
| Agent CLI eval, dev set  | [`runs/dev/`](runs/dev/): `plans.jsonl`, `tool-log.jsonl`, `eval-report.txt` (ends in `PASS`), `eval-summary.json`       |
| Pull requests            | `git log --first-parent main`: every change reached `main` as a merge commit of a PR with the four required checks green |
| CI run for the tag `pa3` | https://github.com/DuyITLOR/ai-travel-planner/actions/workflows/ci.yml?query=branch%3Apa3                                |

## Where each criterion lives

| #   | Criterion                                 | Where                                                                                                                                                                                                                                                                                                                                                                                                               |
| --- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Search and groups on the deployment       | Search: `/explore` (filters, map, place pages, notebook). Groups: `/trips` ([`docs/contract/trips.md`](docs/contract/trips.md)): a total budget, a cap each member sets for themselves, 7-day invite links, at most 8 members. RLS in [`supabase/migrations/*_create_trips.sql`](supabase/migrations/) and [`*_trips_invite_set_by_database.sql`](supabase/migrations/)                                             |
| 2   | The agent works through 7 tools           | [`apps/api/src/agent/`](apps/api/src/agent/): `get_profile`, `search_places`, `get_menu`, `get_travel_time`, `get_weather`, `compute_cost`, `validate_plan` ([`docs/contract/agent.md`](docs/contract/agent.md)). Limits in [`agent/run.rs`](apps/api/src/agent/run.rs): `MAX_TOOL_CALLS = 12`, `DEADLINE = 90 s`, `REPAIR_ROUNDS = 2`                                                                              |
| 3   | Two confirmations before anything is kept | The six steps of `/itinerary`: the user confirms the places the agent scored (step 3 "Chọn điểm"), then reviews the checked schedule and presses Save (step 6 "Xem lại và lưu"). Nothing reaches a group without that Save: see "Saving into a group" below                                                                                                                                                         |
| 4   | Backend validator                         | [`apps/api/src/agent/validator.rs`](apps/api/src/agent/validator.rs), run by the agent (`validate_plan`), by `POST /itineraries/check`, and again on every save and read ([`docs/contract/itineraries.md`](docs/contract/itineraries.md)): `outside-opening-hours`, `overlap`, `travel-too-long`, `rain-outdoor`, `over-budget` / `over-group-budget` (plus `outside-trip-window`, `unknown-place`, `unknown-item`) |
| 5   | Agent CLI and the committed eval run      | [`apps/api/src/bin/agent_eval.rs`](apps/api/src/bin/agent_eval.rs) on [`eval/dev-set/`](eval/dev-set/) with the unmodified [`eval/eval.mjs`](eval/eval.mjs); result in [`runs/dev/`](runs/dev/)                                                                                                                                                                                                                     |
| 6   | Tests first, one part per commit          | Contract commit, then code with its tests, per feature; see "History" below                                                                                                                                                                                                                                                                                                                                         |
| 7   | AI-LOG                                    | [`AI-LOG.md`](AI-LOG.md), PA#3 entries from 2026-12-09                                                                                                                                                                                                                                                                                                                                                              |

## Saving into a group

The rubric's hard rule is that a schedule never reaches a group without Save. That rule is in the
server, not only in the screen:

- A schedule reaches a group only through `POST` or `PUT /itineraries` with `tripId`
  ([`docs/contract/itineraries.md`](docs/contract/itineraries.md) section 3.2 "Lưu vào nhóm"). The
  agent itself never writes to a group: its turn ends with a draft the user reviews.
- The caller must be a member of that trip (`404 trip-not-found` otherwise). Before the rules run, the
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
(14 cases, including a rejected plan that never reaches the group and the lowest cap of another member
binding the author), [`supabase/tests/database/itineraries_in_trips.test.sql`](supabase/tests/database/itineraries_in_trips.test.sql)
(pgTAP, 11 cases on the policies).

## Eval result

`node eval/eval.mjs` on the committed run (12 dev-set requests, the product owners' `data/` and the dev
set's frozen weather):

| Measure                               | Result         | Bar    |
| ------------------------------------- | -------------- | ------ |
| Plans over a cap or the group total   | 0              | 0      |
| Plans with any violation              | 0              | 0      |
| Tool calls with the correct structure | 75 / 75 (100%) | ≥ 80%  |
| Time for one plan, p90                | 28 s           | < 60 s |
| Slowest plan                          | 33.3 s         | ≤ 90 s |
| Most tool calls in one plan           | 10             | ≤ 12   |

The CLI uses the fallback architecture of the brief (section 5): code calls the tools in a fixed
order, the model (`gemini-3.5-flash` through the gateway) only ranks the candidate places, and a
greedy scheduler places the times. `--no-model` ranks by shared interests without a model and also
passes.

## History

- Contracts first: each feature's `docs/contract/*.md` change is its own commit before the handler
  (for groups: `trips.md`; for saving into a group: the `itineraries.md` commit before the database,
  api and web commits).
- Tests come with the code they cover, in the same commit, or in the commit before it.
- No branch was rebased or force-pushed after it was pushed; branches took `main` in by merge.

## How to re-run

```bash
git clone https://github.com/DuyITLOR/ai-travel-planner && cd ai-travel-planner
git checkout pa3
pnpm install --frozen-lockfile  # Node 20, pnpm 10, rustup (Rust 1.100.0 from rust-toolchain.toml)
pnpm lint && pnpm format:check && pnpm typecheck && pnpm test
# the committed eval run (no model call):
node eval/eval.mjs --data data --requests eval/dev-set/requests.jsonl \
  --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl
# database policies (local Supabase):
supabase start && supabase test db
```
