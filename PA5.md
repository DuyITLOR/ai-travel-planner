# PA#5 — Final build, running and observed

Team: Lê Nhựt Duy (23127178) · Nguyễn Thành Dâng (23127334) · Trương Thành Đạt (23127344)
Repository: https://github.com/DuyITLOR/ai-travel-planner · Submitted commit: tag [`pa5`](https://github.com/DuyITLOR/ai-travel-planner/tree/pa5) (<!-- TODO short sha -->)

## Public deployment

| What    | URL                                                                                      |
| ------- | ---------------------------------------------------------------------------------------- |
| Web app | https://ai-travel-planner.duyitlor.dev                                                   |
| API     | https://ai-travel-api.duyitlor.dev                                                       |
| Version | https://ai-travel-api.duyitlor.dev/health → `"commit": "<!-- TODO short sha of pa5 -->"` |

The web footer also shows the short commit hash <!-- TODO: add the footer, or delete this sentence -->. Accounts for every role (two members, a business account, an admin) and read-only observability access are in `ACCESS.md` (in the zip, never in git).

The app runs on an always-on VM, so there is no cold start.

## How it is deployed

Both apps run as Docker containers (compose project `travel`, `deploy/docker-compose.yml`) on our own VM. The VM's Caddy terminates HTTPS and proxies to `travel-web:3000` and `travel-api:4000` (`deploy/Caddyfile.travel`). The database and auth are Supabase cloud.

- **Automatic:** merge to `main` → CI passes → `.github/workflows/cd.yml` runs on the self-hosted runner on the VM: it checks out the tested commit and runs `deploy/scripts/deploy.sh`, which builds the images, tags them `travel-<api|web>:<sha>`, exports `GIT_SHA` (reported by `/health` as `commit`), restarts the containers and runs `deploy/scripts/health-check.sh`. Each run is listed under the repo's _Deployments → production_.
- **By hand:** Actions → CD → _Run workflow_ (component `all|api|web`), or on the VM: `deploy/scripts/deploy.sh [api|web|all]`.
- **Database migrations:** `supabase/migrations`, applied to the cloud project with `supabase db push` (asked first, never from CI).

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

Alternative through git: `git revert <bad-sha>` → PR → merge; CD deploys the revert.

<!-- TODO: rehearse once and record it: "Rehearsed on <date>: <new-sha> → <old-sha> in <n> s, /health before/after: <links/screenshot>". Then redeploy pa5. -->

Database migrations are forward-only; undoing one means a new migration.

## Scope (brief section 4)

| Part                    | Status                             | Where to try it                                                                    |
| ----------------------- | ---------------------------------- | ---------------------------------------------------------------------------------- |
| 1. Places               | <!-- TODO done / partial / cut --> | `/explore` → a place → `/places/<id>` (description, photos, map, menu with prices) |
| 2. Accounts             | <!-- TODO -->                      | `/sign-in`, `/profile/travel` (interests)                                          |
| 3. Your places          | <!-- TODO -->                      | `/notebook` (want-to-go, check-in, map of visits); review on `/places/<id>`        |
| 4. Groups               | <!-- TODO -->                      | `/trips/new`, `/trips/<id>` (total, caps, invite link), `/trips/join/<token>`      |
| 5. Weather and holidays | <!-- TODO -->                      | `/itinerary`                                                                       |
| 6. Both modes           | <!-- TODO -->                      | `/itinerary` (agent and manual)                                                    |
| 7. Editing together     | <!-- TODO -->                      | `/itinerary/<id>` with Member A and Member B at once                               |
| 8. Report a problem     | <!-- TODO -->                      | a stop in `/itinerary/<id>`; list at `/admin/reports`                              |
| 9. Posts                | <!-- TODO -->                      | `/community`; approval at `/admin/posts`                                           |
| 10. Travel companions   | <!-- TODO -->                      | `/companions`                                                                      |

### Parts the product owners cut

<!-- TODO: one line per cut, with the link to the post under "AI Travel Planner — questions for the product owners". Delete this section if nothing was cut. -->

## Observability

- Logs: <!-- TODO: tool + link (read-only account in ACCESS.md) -->. Every line is JSON with `level`, `time`, `service`, `run_id` (plus `trace_id`). The run id is the `conversationId` of the planning chat (shown in the URL); one conversation per plan. Search a run with `run_id="<id>"`.
- Traces: <!-- TODO: link -->. One trace per agent turn: `agent.run` → `model.call` (model, tokens, cost) / `tool.<name>` (duration, `schema_ok`) / `repair.round` / `validator.final`.
- Dashboard: <!-- TODO: link -->. Panels: plans per hour, plan time p50/p90, tool calls with correct structure (%), repair rounds, violations blocked, runs stopped by the 12-call / 90-second limit, model errors and timeouts, model spend vs cap.
- Nothing from a member's name or email reaches a prompt or a log line; only places and interests do (brief section 3). Redaction: <!-- TODO: file/function -->.

## SLO and alert

- **SLO:** <!-- TODO e.g. 90% of plan runs return a validated schedule within 60 seconds, measured over a rolling 1-hour window, in production. -->
- **Alert:** <!-- TODO: rule expression, evaluation interval, where it notifies -->
- **Fired:** <!-- TODO: date + time (UTC+7), link/screenshot of alert history, matching log lines `run_id=...` -->

## Agent against manual mode

See [docs/manual-vs-agent.md](docs/manual-vs-agent.md). Result: median agent ÷ manual = <!-- TODO --> (target ≤ 0.5: <!-- TODO met / missed -->).

## Post-mortem

[docs/postmortem/<!-- TODO YYYY-MM-DD-slug -->.md](docs/postmortem/)

## Walkthrough recording

<!-- TODO: unlisted video link, ≤ 12 min, one continuous recording, made after tagging pa5 -->

## Also in this submission

- [AI-LOG.md](AI-LOG.md) (PA#5 entries at the end)
- [SELF_ASSESSMENT_REPORT.md](SELF_ASSESSMENT_REPORT.md) (earlier reports: [PA#4](docs/pa4/SELF_ASSESSMENT_REPORT.md), [PA#3](docs/pa3/SELF_ASSESSMENT_REPORT.md))
