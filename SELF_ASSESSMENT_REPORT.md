# SELF_ASSESSMENT_REPORT — PA#3 Prototype with the LLM feature running

**Team:** 23127178 Lê Nhựt Duy · 23127334 Nguyễn Thành Dâng · 23127344 Trương Thành Đạt
**Repository:** https://github.com/DuyITLOR/ai-travel-planner · **Tag:** `pa3` · **Links:** [`PA3.md`](PA3.md)
**Video:** https://youtu.be/_eRhm2HyVlE · **Test accounts:** [`PA3.md`](PA3.md#test-accounts)
**PA#2 report:** [`docs/pa2/SELF_ASSESSMENT_REPORT.md`](docs/pa2/SELF_ASSESSMENT_REPORT.md)

| #   | Criterion                            | Max | Claimed | Evidence                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------ | --- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Search and groups on the deployment  | 20  | 19      | https://ai-travel-planner.duyitlor.dev with four test accounts in one group. `/explore`: type, district, price up to a level, open at a weekday and time, map, place pages with menus. `/trips` ([`trips.md`](docs/contract/trips.md)): total budget, own cap, 7-day invite, at most 8. Data version in README. Minus 1: see below                                          |
| 2   | The agent works through 7 tools      | 25  | 23      | Seven tools in [`apps/api/src/agent/`](apps/api/src/agent/); 12 calls (server searches included), 90 s, 2 repair rounds per turn, red `limitReached`; caps and total from the trip ([`agent.md`](docs/contract/agent.md) 6d); no name or email in the prompt (4.9, tests and `AGENT_PROMPT_LOG`). Model and cost of one plan in README and AI-LOG. Minus 2: see below       |
| 3   | Two confirmations                    | 15  | 15      | `/itinerary` step 3 (keep, pin or drop at least 8 offered places; schedule takes only offered places, pinned ones must be in it) and step 6 (review, then Save). Save into a group needs an `Idempotency-Key` (twice = one plan) and is rechecked with the trip's limits ([`itineraries.md`](docs/contract/itineraries.md) 3.2). One Save path: the PA#2 save answers `410` |
| 4   | Backend validator                    | 20  | 19      | [`validator.rs`](apps/api/src/agent/validator.rs): hours, overlap, travel time, rain, lowest cap and group total; on check, on every save (`422 plan-rejected`, nothing stored, the five reviewer cases tested) and read; only the api writes itineraries (database trigger). No forecast → `rain-unchecked` warning. Minus 1: see below                                    |
| 5   | Agent CLI and the committed eval run | 10  | 10      | One root command in README; [`runs/dev/eval-report.txt`](runs/dev/eval-report.txt) ends in `PASS` (0 violations, 75/75 tool calls well-formed, p90 28 s). 90 s deadline per request and tests with a fake model. `data/`, `eval/` byte-identical (`data/** -text`)                                                                                                          |
| 6   | Tests first, one part per commit     | 5   | 1       | From December 13 every fix is contract → failing test → code in its own PR. Scored by the rubric's band for a loosened test: see below                                                                                                                                                                                                                                      |
| 7   | AI-LOG                               | 5   | 3       | [`AI-LOG.md`](AI-LOG.md): model and cost of one plan, entries for December 13 with what was kept, changed and rejected. Minus 2: see below                                                                                                                                                                                                                                  |
|     | **Total**                            | 100 | **90**  |                                                                                                                                                                                                                                                                                                                                                                             |

## What we did not manage

- **A loosened test in the history (criterion 6).** `ca377c0` (December 10) raised the agent's limit
  from 90 s to 300 s and changed the test's expected value in the same commit. `98315d8` put 90 s
  back, but the commit stays: we did not rewrite history. Before December 13 several commits also mix
  parts (`5f1e78b`, `98315d8`, `fbe7bcc`).
- **AI-LOG entries of two members (criterion 7).** Đạt's and Duy's PA#3 entries list what was done
  without `Tool:`, `Changed:` and `Rejected:` lines, and the December 10 entry does not mention
  `ca377c0`.
- **Two agents (criterion 2).** The committed eval run comes from the CLI's fallback architecture
  (code calls the tools in order, the model only ranks places). The web app's agent lets the model
  call the tools, with our contract's argument names. Tokens per plan are measured for the CLI only,
  not for the web agent, which uses more.
- **A member with a tiny cap in the test group (criterion 1).** A teammate's own account joined the
  test group with a cap of 1,000 VND, so on December 14 a save into that group was refused (the video
  shows it). If it is still there, the four test accounts can save for one person, or in a new group.
- **Rain is a warning, not a rule, without a forecast (criterion 4).** An outdoor stop on a day the
  server has no forecast for is flagged `rain-unchecked` but does not block Save. The 422 tests on Save
  were committed on December 13, after the code of December 10.
- **Groups reached the deployment last.** Groups and saving into a group were merged in the final
  days, together with their database migrations.

**Zip name:** `23127178-23127334-23127344_90.zip`
