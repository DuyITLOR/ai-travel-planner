# Observability: logs, traces, metrics, SLO and alert

How to see what the planning agent did, how fast and how well it does it, and when it gets too
slow. Everything is in our own admin area (`/admin`). Traces can also go to an Arize Phoenix server
(below); that is off unless configured.

Specs: `docs/contract/agent.md` 4.10 (traces, run logs, log format) and 4.11 (SLO, alert, model
cost); `docs/contract/admin.md` 5.13–5.16 (the admin endpoints).

## Where things live

| What                       | Where                                                                                     |
| -------------------------- | ----------------------------------------------------------------------------------------- |
| Every api log line         | stdout of the api container (`docker logs`, or the host's log view), one JSON object each |
| Every stored log line      | table `api_logs` (INFO and above, 14 days); `/admin/logs?id=<any id>` (admin.md 5.18)     |
| The log lines of one turn  | `agent_runs.logs`, shown under each turn on `/admin/agent/<conversationId>`               |
| The trace of one turn      | `agent_runs.steps`, shown as a timeline on the same page                                  |
| The dashboard              | `/admin/metrics` (`GET /admin/agent-metrics?hours=1..168`)                                |
| The alert history          | `/admin/metrics`, bottom table (`GET /admin/alerts`); table `agent_alerts`                |
| Alert notifications        | the webhook in `ALERT_WEBHOOK_URL` (Discord-compatible), when it is set                   |
| Planning sessions          | `/admin/sessions` (`GET /admin/plan-sessions?hours=1..168`); table `plan_sessions`        |
| Place reports of one run   | **Báo cáo từ lịch này** on `/admin/agent/<conversationId>` (`?conversationId=` of 5.11)   |

Admins (`profiles.is_admin`) see all of `/admin`; an observer (`profiles.is_observer`) sees only the four
observability pages (Nhật ký Agent, Chỉ số, Phiên lập lịch, Log hệ thống) and every other admin endpoint answers
it `403 not-admin`. `agent_runs` and `agent_alerts` have RLS on and no
policy: only the api reads and writes them.

## Phoenix (optional)

With `HERMES_PHOENIX_ENDPOINT` set in the api's env, every finished `suggest` and `schedule` turn is
also sent to that Phoenix (`apps/api/src/observe/phoenix.rs`), project `claw-tracing`:

- one trace per turn, its trace id the `run_id` without dashes, its session the conversation id;
- one span per step of `agent_runs.steps`: model calls (tokens), tools, validator runs, repair rounds;
- on each tool span its arguments and result, and on each model call the prompt and the answer, unless
  `HERMES_PHOENIX_CAPTURE=metadata`. The model gets the tool results too; they are shown on the tool spans only.

It is sent in the background after the reply is saved. If Phoenix is down, the trace is lost with a
`WARN` line and the turn is not affected.

## Log lines

Each line on stdout is one JSON object:

```json
{
  "time": "2026-12-23T08:15:01.204511Z",
  "level": "INFO",
  "service": "atp-api",
  "target": "atp_api::agent::run",
  "message": "model call",
  "fields": { "elapsed_ms": 2810, "outcome": "text", "prompt_tokens": 6020, "completion_tokens": 410 },
  "run_id": "0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650",
  "conversation_id": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "turn": "schedule"
}
```

`run_id`, `conversation_id` and `turn` are present on every line written inside an agent turn
(the `agent_turn` span). `LOG_FORMAT=text` switches back to the human-readable format for local
development.

What a turn logs: one `model call` line per request to the model (time, outcome, tokens), one
`agent run` line at the end (tool calls, repair rounds, blocked violations, outcome, elapsed
time), and warnings (a profile or feed that could not be read, a message that could not be
saved). Log lines never hold a prompt, a name, an email or text a user typed.

### Planning sessions and place reports

A planning session runs from opening `/itinerary` to pressing Save (docs/contract/itineraries.md
4.8). Each step writes one line with ids and counts only:

| `message`               | `fields`                                                                                          |
| ----------------------- | ------------------------------------------------------------------------------------------------- |
| `plan session opened`   | `session_id`                                                                                      |
| `plan session check`    | `session_id`, `violations` (a `POST /itineraries/check` that found some)                         |
| `plan session rejected` | `session_id`, `violations` (a save refused with `422 plan-rejected`)                              |
| `plan session saved`    | `session_id`, `mode`, `elapsed_ms`, `edits`, `violations_blocked`, `itinerary_id`, `conversation_id` |
| `place report filed`    | `report_id`, `place_id`, `reason`, `itinerary_id`, `conversation_id` (docs/contract/admin.md 4.3) |

`/admin/sessions` shows the same sessions with the median time to Save for each mode and the
agent-to-manual ratio. A report filed from a saved itinerary keeps that itinerary's
`conversation_id`, so `grep '"conversation_id":"<id>"'` on stdout finds the agent run's lines and
the reports against the plan it built.

### Every log line of one run

1. Open **Nhật ký Agent** (`/admin/agent`), paste a run id or a conversation id, press **Tìm**.
2. Open the conversation. Each turn shows its run id, its steps with durations, and
   **Log của lượt**: the lines written during that turn, in order (at most 200, each value cut to
   2 KiB).
3. The same lines are on stdout with that `run_id`, e.g.
   `docker logs travel-api 2>&1 | grep '"run_id":"0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650"'`.

Lines written after the turn's trace is saved (a failed trace save, `slo alert fired`) are not in
**Log của lượt**; they are on stdout and in **Log hệ thống**, still with the turn's `run_id`.

### Every log line of any id (`/admin/logs`)

Every JSON line at INFO or above, in a turn or not (plan sessions, place reports, alerts, startup,
warnings), is also queued for the table `api_logs` and kept 14 days, so it survives a restart or a
recreated container. With each line the api keeps the UUIDs it mentions: the turn's `run_id` and
`conversation_id` and every UUID in the message or a field value.

1. Open **Log hệ thống** (`/admin/logs`), paste any id (run, conversation, planning session,
   itinerary, alert, report) and press **Tìm**: every line that mentions it, newest first, with
   time (Asia/Ho_Chi_Minh), level, message and fields. Without an id it shows the newest 200 lines;
   **Mức** keeps WARN and ERROR, or ERROR only.
2. `/admin/sessions` links each session to its lines (**Log của phiên**), and a conversation page to
   **Mọi log có id này**.

Storing never blocks a request: lines go through a queue of 10 000 to one writer task that inserts
every second or every 200 lines; a full queue drops the line (stdout still has it) and the writer
logs how many. The writer's own lines and `sqlx`'s are not stored, so storing never feeds itself.
Without `DATABASE_URL` nothing is stored. The table has RLS on and no policy: only the api reads it,
after the admin check.

## Traces

Each turn's steps: every model call (with the model name and its prompt and completion tokens),
every tool call (with whether its arguments had the right structure), every run of the schedule
rules and every repair round, each with its start and duration. The turn also records which plan
of the conversation it belongs to (`planSeq`) and the limit that stopped it (`limitHit`:
`tool-calls`, `deadline`, `repairs`, `plan-spent`, `server-schedule`).

## Dashboard (`/admin/metrics`)

For a window of 1 hour to 7 days (24 hours by default):

- plans per hour, and plan time p50/p90;
- turn time p50/p90;
- share of tool calls with a correct structure;
- repair rounds, and violations the validator blocked, by rule;
- turns stopped by each limit (12 tool calls, 90 seconds, repairs, ...);
- outcomes, including model errors (`agent-unavailable`, `agent-failed`) and timeouts (`timeout`,
  the route's 120-second cut);
- prompt and completion tokens, and model spend in the window and month to date (UTC) against the
  cap;
- the SLO status.

**Plan time** is the agent time of one plan: the sum of `elapsedMs` of the turns of a plan
(conversation, `planSeq`) that has a schedule turn in the window. It leaves out the time the user
spends choosing places between the suggest and the schedule turns. Turns recorded before
`planSeq` existed are counted as turns, not as plans.

**Model spend** is computed in integer micro-USD:
`prompt_tokens × LLM_PRICE_INPUT_MICROUSD_PER_M + completion_tokens × LLM_PRICE_OUTPUT_MICROUSD_PER_M`,
divided by 1,000,000 and rounded down. Defaults: 300000 and 2500000 (gemini-3.5-flash-lite,
US$0.30 and US$2.50 per 1M tokens), cap 5000000 (US$5 a month). The cap is display only; the hard
cap is the model project having no billing attached (README).

## SLO

**90% of agent turns finish within 60 seconds, over the turns started in the last 60 minutes,
judged once that window holds at least 5 turns.**

The SLO is on turns (each `/agent/suggest` and `/agent/schedule` turn on its own), not on whole
plans; plan time is on the dashboard next to it. Settings (api env, all optional):

| Variable             | Default | Range     |
| -------------------- | ------- | --------- |
| `SLO_TURN_SECONDS`   | 60      | 1–3600    |
| `SLO_TARGET_PERCENT` | 90      | 1–100     |
| `SLO_WINDOW_MINUTES` | 60      | 1–10080   |
| `SLO_MIN_TURNS`      | 5       | 1–10000   |

A bad value logs a warning and uses the default. The values in use are logged at startup
(`agent turn SLO`).

## Alert

After every recorded turn the api judges the SLO on its window:

- **breached and no alert open** → one row in `agent_alerts` (`fired_at`, the percent within, the
  thresholds, the number of turns, the run id that tripped it) and a `WARN` line
  `slo alert fired` with `alert_id` and the turn's `run_id`; if `ALERT_WEBHOOK_URL` is set, the
  api posts `{"content": "..."}` to it (rule, numbers, run id, time; never a name, an email or user
  text), within 5 seconds, in the background. `notified` is set when the webhook answers 2xx.
- **breached and an alert open** → nothing new: at most one open alert per rule, enforced by a
  partial unique index even when two turns finish together.
- **back within the SLO** → the open alert gets `resolved_at`, and an `INFO` line
  `slo alert resolved`.

Judging the SLO, saving the alert and calling the webhook never fail or delay a turn; errors are
only logged.

### Making it fire (rehearsal)

Real turns at the default thresholds rarely take 60 seconds, so the alert is shown with a
deliberately low threshold, on real runs:

1. Set `SLO_TURN_SECONDS=1` (and, to make it quicker, `SLO_MIN_TURNS=3`) in the api env, restart
   the api. The startup line `agent turn SLO` shows the values.
2. Run three or more agent turns (any trip request in the chat). Real turns with a model call take
   more than one second, so the window falls under 90%.
3. `/admin/metrics` shows the SLO as **Vi phạm** and a new row in **Lịch sử alert**; its run id
   links to the turn in Nhật ký Agent. stdout has the `slo alert fired` line with the same
   `alert_id` and `run_id`, at the same time as `fired_at`.
4. Put the thresholds back (unset them) and restart. The next turns resolve the alert once the
   window is within the SLO again.

This is a rehearsal with a lowered threshold, stated as such; the alert row, the log line and the
webhook message are from real turns.

## Privacy

- Log lines and the webhook text hold ids, names of tools, times, counts, tokens and rule codes:
  no prompt, no name, no email, no text a user typed (tests: `apps/api/tests/agent_run_logs.rs`,
  `apps/api/tests/slo_alert.rs`, `apps/api/tests/plan_sessions_contract.rs`,
  `apps/api/tests/place_report_run_link.rs`). `plan_sessions` holds ids, counts and times only.
- The admin pages show a conversation's owner display name and the messages users typed: those
  are admin views of user data, not logs, and only admins can open them.
- `AGENT_PROMPT_LOG` (every model request appended to a file) is for eval runs on a laptop: it is not in
  `deploy/.env.example` and stays unset on the VM, so no prompt is written anywhere on the deployment. It
  writes a file, never a log line, and a prompt holds places, interests, times and amounts only.
- The observer account in `ACCESS.md` reads the observability pages only; it cannot review, hide or change
  anything.
- `HERMES_PHOENIX_*` is unset by default. When set with `sanitized` (the default) or `full`, prompts, the text
  users typed included, leave for that server. `sanitized` removes emails, phone numbers and key-like strings,
  not names; `metadata` sends no message at all. The caller's id is never sent.
- `ALERT_WEBHOOK_URL` holds the webhook's secret: it lives only in the api's env (`deploy/.env` on
  the VPS) and is never logged.

## What graders need (ACCESS.md)

`ACCESS.md` (in the zip, never in git) gives:

- the read-only **observer** account `pa5.observer@example.com`, which opens `/admin/agent`, `/admin/metrics`,
  `/admin/sessions` and `/admin/logs` and nothing else (the admin account opens them too);
- no shell access is needed: every `INFO`+ api line is kept 14 days and found on `/admin/logs` by any id it
  names (run, conversation, planning session, alert);
- the alert, its thresholds and the time and ids of its firing are in `PA5.md` "SLO and alert"; the alert
  history is the bottom table of `/admin/metrics`.
