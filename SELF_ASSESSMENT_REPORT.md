# SELF_ASSESSMENT_REPORT — PA#3 Prototype with the LLM feature running

**Team:** 23127178 Lê Nhựt Duy · 23127334 Nguyễn Thành Dâng · 23127344 Trương Thành Đạt
**Repository:** https://github.com/DuyITLOR/ai-travel-planner · **Tag:** `pa3` · **Links:** [`PA3.md`](PA3.md)
**PA#2 report:** [`docs/pa2/SELF_ASSESSMENT_REPORT.md`](docs/pa2/SELF_ASSESSMENT_REPORT.md)

| #   | Criterion                            | Max | Claimed | Evidence                                                                                                                                                                                                                                                                               |
| --- | ------------------------------------ | --- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Search and groups on the deployment  | 20  | 20      | https://ai-travel-planner.duyitlor.dev: `/explore` (search, filters, map, place pages) and `/trips` (create, invite link, join, own cap, owner-only settings). Contract [`trips.md`](docs/contract/trips.md), RLS and pgTAP tests in `supabase/`                                       |
| 2   | The agent works through 7 tools      | 25  | 22      | Seven tools in [`apps/api/src/agent/`](apps/api/src/agent/), limits 12 calls / 90 s / 2 repair rounds in [`run.rs`](apps/api/src/agent/run.rs), contract [`agent.md`](docs/contract/agent.md). Minus 3: see "What we did not manage"                                                   |
| 3   | Two confirmations                    | 15  | 15      | Step 3 (the user keeps or drops the places the agent scored) and step 6 (review, then Save) of `/itinerary`. A plan reaches a group only through Save, checked by the server with the group's limits ([`itineraries.md`](docs/contract/itineraries.md) 3.2, [`PA3.md`](PA3.md))        |
| 4   | Backend validator                    | 20  | 20      | [`validator.rs`](apps/api/src/agent/validator.rs): opening hours, overlap, travel time, rain at outdoor stops, budget (lowest cap and group total). Runs in the agent, on check, on every save (`422 plan-rejected`, nothing stored) and on every read                                 |
| 5   | Agent CLI and the committed eval run | 10  | 10      | [`agent_eval.rs`](apps/api/src/bin/agent_eval.rs); [`runs/dev/eval-report.txt`](runs/dev/eval-report.txt) ends in `PASS`: 0 violations, 75/75 tool calls well-formed, p90 28 s, at most 10 calls. `eval.mjs` and `eval/dev-set/` are byte-identical to the published zip               |
| 6   | Tests first, one part per commit     | 5   | 3       | Contract commits before code; most `feat`/`fix` commits carry their tests. Minus 2: see below                                                                                                                                                                                          |
| 7   | AI-LOG                               | 5   | 5       | [`AI-LOG.md`](AI-LOG.md): PA#3 entries with what was kept, changed and rejected (a review that found the owner could set an invite token through PostgREST, a `NUL` byte answered with 500, a pasted amount read as another number, a link colour found only by looking at the screen) |
|     | **Total**                            | 100 | **95**  |                                                                                                                                                                                                                                                                                        |

## What we did not manage

- **Two agents.** The committed eval run comes from the CLI's fallback architecture (code calls the
  tools in order, the model only ranks places). The web app's agent lets the model call the tools,
  and its tool arguments use our contract's names (`placeId`, `fromPlaceId`, ...) rather than the
  names the eval README scores (`place`, `from`, ...). The CLI's log uses the README names, so the
  eval passes, but it measures the CLI, not the app's agent loop.
- **Tests first is uneven across the team.** Counting `feat`/`fix` commits that touch code since
  `pa2`, about half carry a test in the same commit (62 of 115 across the team); many of the
  others are covered by a test commit just before or after, some only later. We did not rewrite
  history to hide that.
- **Groups reached the deployment last.** Groups and saving into a group were merged in the final
  days before the deadline, together with their two database migrations.

**Zip name:** `23127178-23127334-23127344_95.zip`
