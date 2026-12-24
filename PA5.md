# PA#5 — Final build, running and observed

Team: Lê Nhựt Duy (23127178) · Nguyễn Thành Dâng (23127334) · Trương Thành Đạt (23127344)
Repository: https://github.com/DuyITLOR/ai-travel-planner · Submitted commit: tag [`pa5`](https://github.com/DuyITLOR/ai-travel-planner/tree/pa5); `git rev-parse --short pa5` is the `commit` that `/health` reports

## Public deployment

| What    | URL                                                                                 |
| ------- | ----------------------------------------------------------------------------------- |
| Web app | https://ai-travel-planner.duyitlor.dev                                              |
| API     | https://ai-travel-api.duyitlor.dev                                                  |
| Version | https://ai-travel-api.duyitlor.dev/health → `"commit"` = short sha of the `pa5` tag |

The web footer (member and admin pages) also shows the api's short commit hash, read from `/health` ("Phiên bản …"). Accounts for every role (two members, a business account, an admin) and read-only observability access are in `ACCESS.md` (in the zip, never in git).

The app runs on an always-on VM, so there is no cold start.

## How it is deployed

Both apps run as Docker containers (compose project `travel`, `deploy/docker-compose.yml`) on our own VM. The VM's Caddy terminates HTTPS and proxies to `travel-web:3000` and `travel-api:4000` (`deploy/Caddyfile.travel`). The database and auth are Supabase cloud.

- **Automatic:** merge to `main` → CI passes → `.github/workflows/cd.yml` runs on the self-hosted runner on the VM: it checks out the tested commit and runs `deploy/scripts/deploy.sh`, which builds the images, tags them `travel-<api|web>:<sha>`, exports `GIT_SHA` (reported by `/health` as `commit`), restarts the containers and runs `deploy/scripts/health-check.sh`. Each run is listed under the repo's _Deployments → production_.
- **The `pa5` tag** is the commit CD built last and `/health` reports. Order: PR #99 (the PA#5 features) was merged on 24 Dec as `382c40e`; the hand-in documents are merged last, and after that CD run `git tag pa5 <the sha /health shows>` is pushed. Nothing is merged to `main` after that until marking ends (every merge redeploys). Before submitting, `git rev-parse --short pa5` must equal `/health`'s `commit` and the footer.
- **By hand:** Actions → CD → _Run workflow_ (component `all|api|web`), or on the VM: `deploy/scripts/deploy.sh [api|web|all]`.
- **CI was red on the first hand-in merge, so it was deployed by hand.** On `9050de6` (the merge of PR #104) CI passed lint, format, typecheck, test and build, but the `eval` job failed: it runs the agent against the real model (`gemini-3.5-flash-lite`) and its step "Every request was answered by the model" fails when a request gets no model answer. On 24 Dec the model gateway answered `429 Too Many Requests` (the Gemini rate limit and quota, used up that day by the 20 timed plans and the CI runs of PRs #100–#104). Run [51526890976](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/51526890976) (5 attempts) and the tag run [51532895369](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/51532895369) show it, e.g. `o06: … ranked by interests (Unavailable("gateway answered 429 Too Many Requests")), 0 violation(s), 3 model call(s), 0 + 0 tokens`. Without a model answer the agent falls back to ranking by interests, and every plan still passed the rules. We left the gate as it is: no `continue-on-error`, no change to the eval or its data. Because CI was not green, the automatic CD was skipped (`cd.yml`, the `if:` of the job), so `9050de6` was deployed by _Run workflow_ ([run 51532732863](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/51532732863)), the same `deploy.sh` and health check. The code is the tested code: the head of PR #104, `a8699b5`, passed all six jobs including `eval` ([run 51526371211](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/51526371211)), its merge has the same tree, and nothing under `apps/`, `packages/` or `deploy/` changed after `185a777`, the last deploy CD made by itself. Once the quota recovered, the next PR (#106, fixes to these documents) passed all six jobs including `eval` ([run 51568947539](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/51568947539)); the CI and CD runs of the `pa5` commit itself are on its page on GitHub. After marking, the CI secret moves to a key in a separate Google Cloud project, so that the CI gate does not spend the quota of the deployment's key.
- **Database migrations:** `supabase/migrations`, applied to the cloud project by hand, never from CI. Supabase CLI 3.5.0 `db push` fails on our config (`[inbucket]`), so each file is run in the dashboard SQL editor inside one transaction together with its `supabase_migrations.schema_migrations` row (AI-LOG 2026-12-23). Migrations only add columns, tables and policies, so the release before still runs on the new schema.

### Where each environment's configuration lives

| Environment | Web                                                                  | API                                                                                                        | Database                                    |
| ----------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| Local       | `apps/web/.env.local` (from `.env.example`)                          | `apps/api/.env` (from `.env.example`)                                                                      | `supabase start`                            |
| Production  | `deploy/.env` on the VM (`NEXT_PUBLIC_*` only, passed as build args) | `deploy/.env` on the VM (mode 600, git-ignored, never leaves the VM; keys listed in `deploy/.env.example`) | Supabase cloud project (`main`, production) |

The model key (`LLM_GATEWAY_API_KEY`) is only in the API container's env; the web container gets no `env_file` and the browser never receives it.

### Going back to the previous release

`deploy.sh` keeps the running image and the one before it (`IMAGE_KEEP=2`). On the VM:

```bash
cd <app dir on the VM>/deploy
docker images travel-api --format '{{.Tag}} {{.CreatedAt}}'   # find the previous sha
docker tag travel-api:<old-sha> travel-api:local
docker tag travel-web:<old-sha> travel-web:local
GIT_SHA=<old-sha> docker compose up -d --no-deps --no-build travel-api travel-web   # GIT_SHA feeds /health
scripts/health-check.sh
curl -s https://ai-travel-api.duyitlor.dev/health      # "commit" must be <old-sha>
```

The same steps as one command, which also refuses a build that is not on the host and checks that `/health` reports the build it switched to: `deploy/scripts/rollback.sh` (the release before) or `deploy/scripts/rollback.sh <sha>` (a given kept build, e.g. forward again to `pa5`). It prints the time the switch took.

Alternative through git: `git revert <bad-sha>` → PR → merge; CD deploys the revert.

**Rehearsed on 24 Dec 2026, 12:07 UTC+7, on the VM** (output kept in AI-LOG "deploy, rollback and alert rehearsal"):

| Step                                                 | `/health` `commit` | Time taken                                          |
| ---------------------------------------------------- | ------------------ | --------------------------------------------------- |
| before (05:07:31Z)                                   | `185a777`          |                                                     |
| `deploy/scripts/rollback.sh` (the build before)      | `b5e3399`          | 11 s, `[rollback] done in 11 s: 185a777 -> b5e3399` |
| `deploy/scripts/rollback.sh 185a777` (forward again) | `185a777`          | 11 s, finished 05:07:55Z                            |

The kept build before `185a777` was tagged `b5e3399`, not the previous deploy `0246119`: `b5e3399` and `0246119` differ only in documents and `deploy/scripts/rollback.sh` (`git diff --stat b5e3399 0246119 -- apps packages deploy/docker` is empty), so they built the same images with the same creation time, and `deploy.sh`, which ranks kept tags by image creation time, kept one of the two. The switch therefore went back to the release before `185a777` (the web image without the role badge of PR #102); the name on `/health` is the tag it was started with.

Database migrations are forward-only; undoing one means a new migration.

## Scope (brief section 4)

| Part                    | Status | Where to try it                                                                    |
| ----------------------- | ------ | ---------------------------------------------------------------------------------- |
| 1. Places               | done   | `/explore` → a place → `/places/<id>` (description, photos, map, menu with prices) |
| 2. Accounts             | done   | `/sign-in`, `/profile/travel` (interests)                                          |
| 3. Your places          | done   | `/notebook` (want-to-go, check-in, map of visits); review on `/places/<id>`        |
| 4. Groups               | done   | `/trips/new`, `/trips/<id>` (total, caps, invite link), `/trips/join/<token>`      |
| 5. Weather and holidays | done   | `/itinerary`                                                                       |
| 6. Both modes           | done   | `/itinerary` (agent and manual)                                                    |
| 7. Editing together     | done   | `/itinerary/<id>` with Member A and Member B at once                               |
| 8. Report a problem     | done   | a stop in `/itinerary/<id>`; list at `/admin/reports`                              |
| 9. Posts                | done   | `/community`; approval at `/admin/posts`                                           |
| 10. Travel companions   | done   | `/companions`                                                                      |

How the newer parts behave:

- **5. Holidays:** a date that is a Vietnamese public holiday (1 Jan, 30 Apr, 1 May, 2 Sep, Tết and Hùng Kings by year) adds the warning `public-holiday` to the check and the saved plan ("Ngày 01/01 là ngày lễ …"), and the agent prefers places with reliable hours that day (`docs/contract/agent.md` 4.5). Rain moves outdoor stops as before.
- **7. Editing together:** every member of the group can press **Sửa** on a group plan. Each save sends the version it read; a save over a newer version answers `409 itinerary-conflict` with the current copy, and the screen says who saved and when, with **Xem bản mới** / **Giữ bản của tôi**. Nothing is overwritten silently (`docs/contract/itineraries.md` 4.5).
- **8. Report a problem:** **Báo sai thông tin** under each stop sends the plan's id; the report keeps the plan's agent conversation, `/admin/reports?kind=places` links it to **Xem nhật ký Agent**, and that run's page lists **Báo cáo từ lịch này**. The api writes a `place report filed` log line with the same `conversation_id`.

### Parts the product owners cut

None: every part is built.

## Observability

Everything is in our own admin area. The read-only access is the **observer** account in `ACCESS.md` (`profiles.is_observer`): it sees only the four observability pages, Nhật ký Agent, Chỉ số, Phiên lập lịch and Log hệ thống, with an **Observer · chỉ xem** badge in the header; the other admin pages are 404 for it and every other admin endpoint answers it `403 not-admin` (`docs/contract/admin.md` 2 and 5.13–5.18, `apps/api/tests/admin_observer_contract.rs`). The marking observer is `pa5.observer@example.com` (made 24 Dec, `is_observer` set in the SQL editor and checked: observer `true`, admin `false`). Details: [docs/observability.md](docs/observability.md).

- **Logs:** every api line is one JSON object on stdout with `time`, `level`, `service` (`atp-api`), `target`, `message`, `fields`, and inside an agent turn `run_id`, `conversation_id` and `turn`. All lines of one turn are kept with the run: **Nhật ký Agent** (`/admin/agent`) → paste a run id or conversation id → **Log của lượt**. Every line at `INFO` or above, inside a turn or not, is also stored for 14 days with the ids it names: **Log hệ thống** (`/admin/logs`) → paste any run, conversation, planning session, itinerary, alert or report id → every line that names it, with a `WARN`/`ERROR` filter (`docs/contract/admin.md` 5.18). A grader's own runs can be found there by the ids on `/admin/sessions` and `/admin/agent`. On the VM: `docker logs travel-api 2>&1 | grep '"run_id":"<id>"'`.
- **Traces:** the same page, one timeline per turn: each model call (the run's model, prompt and completion tokens), each tool call (name, duration, whether its arguments had the right structure), each repair round and the final validator run, with `limitHit` when a limit stopped it.
- **Dashboard:** `/admin/metrics` (1 h to 7 days): plans per hour, plan time p50/p90, turn time p50/p90, share of tool calls with a correct structure, repair rounds, violations blocked by rule, turns stopped by each limit (12 calls, 90 s, repairs), outcomes incl. model errors and timeouts, model spend in micro-USD against the monthly cap, and the SLO status.
- **Model and cost:** production runs `gemini-3.5-flash-lite` (`LLM_GATEWAY_MODEL`, Google's OpenAI-compatible endpoint). Spend is computed from each model call's prompt and completion tokens at that model's list price, US$0.30 / US$2.50 per 1M tokens (`LLM_PRICE_*_MICROUSD_PER_M`, defaults set to this model), against a US$5 monthly cap. Measured cost of one plan, from the ten agent plans of the comparison (24 Dec 2026, production, `agent_runs` token counts × the prices above): median **US$0.0080**, mean US$0.0091, range US$0.0060–0.0216 (the most expensive, r10, took 9 model calls and 56,105 prompt tokens); the ten plans together cost US$0.091, under 2% of the monthly cap. These are the same `agent_runs` token counts and prices the spend panel of `/admin/metrics` adds up (`apps/api/src/observe/metrics.rs`), taken per plan instead of per window. This supersedes the 13 Dec estimate in AI-LOG "Model and cost of one plan".
- **Planning sessions:** `/admin/sessions`, time from opening a request to Save per mode (used by the manual-vs-agent comparison).
- **No name or email in a prompt or a log line:** the agent's prompt is built from places, interests, times and amounts only; log fields are ids, counts, times and rule codes. Tests: `apps/api/tests/agent_run_logs.rs`, `slo_alert.rs`, `plan_sessions_contract.rs`, `place_report_run_link.rs` (they scan the captured lines for the member's email and name).

## SLO and alert

- **SLO:** 90% of agent turns finish within 60 seconds, over the turns started in the last 60 minutes, judged once that window holds at least 5 turns (`SLO_TURN_SECONDS`, `SLO_TARGET_PERCENT`, `SLO_WINDOW_MINUTES`, `SLO_MIN_TURNS`; `docs/contract/agent.md` 4.11).
- **Per turn, not per plan:** a plan takes 2–3 agent turns (suggest, schedule, sometimes a question), so the SLO is stricter than "a plan within 60 s" per step; the dashboard shows both turn time and plan time (p50/p90).
- **Alert `turn-latency`:** judged after every recorded turn. Breached with no open alert → a row in `agent_alerts`, a `WARN` line `slo alert fired` (`alert_id`, `run_id`) and, when `ALERT_WEBHOOK_URL` is set, a Discord message; back within the SLO → `resolved_at` and `slo alert resolved`. At most one open alert per rule (unique partial index). History: bottom table of `/admin/metrics`.
- **Fired on the deployment:** 2026-12-24 12:17:48 UTC+7 (`fired_at` 05:17:48Z), alert `5807fba6-c8a6-442a-9a5b-c45224f044dc`, run `2f9adde1-9848-40b9-9e28-e120f067ba21` (conversation `52121c0f-5dfb-4670-a591-d9e33dd089f4`). A rehearsal on the VM: `SLO_TURN_SECONDS=1 SLO_MIN_TURNS=1` added to `deploy/.env` at 12:08:10, `travel-api` recreated with the same `GIT_SHA`, one real agent turn (a suggest turn: the turn stopped at choosing places, no plan was saved), then the two lines removed and `travel-api` recreated at 12:18:27 with `/health` still `185a777`. The line on the api's stdout; the same line (12:17:48,141 24-12, `WARN`, `atp_api::observe`) is on **Log hệ thống** (`/admin/logs`) when searched by the alert id (the stored copy keeps every field but `service`, which is the same on every line):

  ```json
  {
    "conversation_id": "52121c0f-5dfb-4670-a591-d9e33dd089f4",
    "fields": {
      "alert_id": "5807fba6-c8a6-442a-9a5b-c45224f044dc",
      "rule": "turn-latency",
      "target_percent": 90,
      "turn_seconds": 1,
      "turns_in_window": 1,
      "value_percent": 0.0,
      "window_minutes": 60
    },
    "level": "WARN",
    "message": "slo alert fired",
    "run_id": "2f9adde1-9848-40b9-9e28-e120f067ba21",
    "service": "atp-api",
    "target": "atp_api::observe",
    "time": "2026-12-24T05:17:48.141511Z",
    "turn": "suggest"
  }
  ```

  The same time is the alert's row in "Lịch sử alert" at the bottom of `/admin/metrics` (12:17 24/12/2026, 0% against 90% within 1 s, 1 turn in 60 minutes, run `2f9adde1-…`). It was still open at 12:25: at the normal thresholds the SLO is judged only once 5 turns fall in a 60-minute window, so it resolves at the first such window that holds. **An open `turn-latency` alert during marking is this rehearsal** (1 s threshold), not a real breach; while it is open the rule does not fire a second time. Whether the Discord webhook sent a message was not recorded.

- **Earlier rehearsal:** 2026-12-23 22:23:46 UTC+7 (`fired_at` 15:23:46Z), alert `0a7f7a42-9b85-4d55-9403-0c8fdbc35269`, run `a3cce18a-739b-4dc7-b8fc-495b5d92eb0e`. This was a rehearsal with the threshold lowered to 1 s (`SLO_TURN_SECONDS=1 SLO_MIN_TURNS=1`), on a local api against the production database; the turn itself ended after 2.8 s with a `401` from the model gateway (the local key was wrong), so it was a real request but not a plan. It resolved by itself at 2026-12-24 10:39 UTC+7 (`resolved_at`), during the comparison runs. The `WARN slo alert fired` line with that `alert_id` and `run_id` was read on that api's output (AI-LOG 2026-12-23 "logs, dashboard, SLO and alert"); it was not kept, because lines outside a turn were stored only from 24 Dec. From pa5 on, the line is kept and found on `/admin/logs` by the alert id.

## Agent against manual mode

See [docs/manual-vs-agent.md](docs/manual-vs-agent.md). Result (20 runs on the deployment, 24 Dec 2026): median agent ÷ manual = **1.27**, target ≤ 0.5 **missed**. The agent was faster only on r01 and r10 (0.85, 0.83); on the other eight it was slower, mostly waiting for the model (2–3 turns, 4–9 model calls). It needed no edit on nine of ten plans (one on r04) against 6–12 edits by hand, and no run had a violation blocked. Reasons per request and the limits of the run (one runner who had seen the requests) are in the doc. The two agent faults the runs showed, asking again for hours the form already sent (r03) and thin schedules (r02: 2 stops in 12 hours; r04: 1 stop in 5 hours), are [issue #105](https://github.com/DuyITLOR/ai-travel-planner/issues/105), owner Trương Thành Đạt, due 7 Jan 2027 (after marking, when merging to `main` is allowed again).

## Post-mortem

[docs/postmortem/2026-12-13-save-skipped-pinned-places.md](docs/postmortem/2026-12-13-save-skipped-pinned-places.md): Save accepted a schedule that dropped the places a member pinned, live on production from 13 to 15 Dec 2026.

## Walkthrough recording

https://youtu.be/dGGeJJGuutw (unlisted, one continuous recording on the public URL: the ten parts of the scope, one agent run, then that run's log and trace and the metrics page).

Recorded on 24 Dec 2026 at about 09:30 (UTC+7), while the deployment ran `382c40e` (the merge of PR #99; its CD run finished at 07:44). That was **before** the `pa5` tag, and the version on screen is `382c40e`. Between `382c40e` and `pa5` the app changed in two places: PR #97 added a search by name to **Bạn đồng hành** (part 10; the parts shown for it, opt in, match score, block and report, are unchanged) and PR #102 added the role badge to the admin header; the rest are the hand-in documents and `deploy/scripts/rollback.sh`.

## Also in this submission

- [AI-LOG.md](AI-LOG.md) (PA#5 entries at the end)
- [SELF_ASSESSMENT_REPORT.md](SELF_ASSESSMENT_REPORT.md) (earlier reports: [PA#4](docs/pa4/SELF_ASSESSMENT_REPORT.md), [PA#3](docs/pa3/SELF_ASSESSMENT_REPORT.md))
