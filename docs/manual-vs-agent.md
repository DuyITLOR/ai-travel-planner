# Agent against manual mode, on 10 requests

Brief section 3, fourth target: the agent gets to a saved schedule with no violations in **at most half** the
time a person takes in manual mode. This file measures it on the deployment
(`https://ai-travel-planner.duyitlor.dev`), with times read from our own system, not a stopwatch.

> **Status:** run on 24 Dec 2026, results below. No number below is estimated: every time, edit count and
> block count comes from the server's `plan session …` events.

## How a time is measured

A **planning session** starts when `/itinerary` is opened for a new request and ends when Save succeeds
(`docs/contract/itineraries.md` 4.8, `docs/observability.md` "Planning sessions"):

- `POST /plan-sessions` when the page opens → log line `plan session opened` (`session_id`, time).
- Every live check of a draft that finds violations → `plan session check` (`violations`).
- Every Save refused by the validator → `plan session rejected` (`violations`, rule codes).
- The Save that succeeds → `plan session saved` (`session_id`, `mode` = `agent` or `manual`, `elapsed_ms`,
  `edits`, `violations_blocked`, `itinerary_id`, `conversation_id`).

`elapsed_ms` is computed by the server from its own two timestamps (opened → saved). The same rows are on the
admin page **Phiên lập lịch** (`/admin/sessions`, admin.md 5.17), which the graders can open with the observer
(or admin) account in `ACCESS.md`.

- **Violations blocked on the way:** manual mode counts the violations in refused saves and in live checks;
  agent mode adds the violations the agent's repair rounds sent back (`agent_runs` repair steps of the
  conversation).
- **Edits:** the web counts every change the person makes to the draft before Save (add, remove, move a stop,
  change a time or an item). In agent mode that is the number of edits made to the agent's schedule, and
  **Chọn lại điểm** (back to choosing the places) and **Dựng lại** (ask the agent for a new schedule) count as
  one edit each, because each throws away the schedule the agent gave.

## The ten requests

Taken from the course dev set (`eval/dev-set/requests.jsonl`, ids `d01`–`d12`), with three changes so that a
person can run them on the deployment: the dates are moved to the marking week (the forecast only covers 16
days and the form does not accept past days); every request is planned by one person, alone, because the
question here is whether one person plans faster and with fewer broken rules by hand or with the agent, and a
group would add the time spent inviting and waiting for a second account to both arms without changing that.
So `d06`, `d11` and `d03` keep their date, hours, start and the first member's interests, with that member's
cap (or, with no caps, half the group total) as the budget; `d04` and `d08` (4–5 members) are left out. `r08`
falls on a public holiday (1 Jan), so part 5 of the scope is exercised too.

| Id | From | Dates | Hours | Starting point | Budget | Group | Interests |
| --- | --- | --- | --- | --- | --- | --- | --- |
| r01 | d01 | 2026-12-28 | 08:00–18:00 | p014 Bưu điện Trung tâm Sài Gòn | 300.000đ, one person | alone | history, culture |
| r02 | d02 | 2026-12-29 | 09:00–21:00 | p079 Chợ Bến Thành | 150.000đ, one person | alone | food, street food |
| r03 | d05 | 2026-12-29 | 17:00–23:30 | p017 Phố đi bộ Nguyễn Huệ | 600.000đ, one person | alone | nightlife, view |
| r04 | d06 | 2026-12-30 | 07:00–12:00 | p020 Hồ Con Rùa | 250.000đ, one person | alone | cafe |
| r05 | d07 | 2026-12-30 | 09:00–17:00 | p016 Nhà hát Thành phố | 500.000đ, one person | alone | nature, photography |
| r06 | d09 | 2026-12-31 | 13:00–22:00 | p099 Phố ẩm thực Vĩnh Khánh | 350.000đ, one person | alone | street food, local life |
| r07 | d10 | 2026-12-31 → 2027-01-01 (2 days) | 08:00–17:00 | p004 Bảo tàng Thành phố | 700.000đ, one person | alone | art, history |
| r08 | d11 | 2027-01-01 (public holiday) | 17:00–22:00 | p017 Phố đi bộ Nguyễn Huệ | 1.000.000đ, one person | alone | art, culture |
| r09 | d12 | 2027-01-02 | 07:30–11:30 | p030 Chùa Bà Thiên Hậu | 100.000đ, one person | alone | religion, history |
| r10 | d03 | 2027-01-02 | 09:00–20:00 | p017 Phố đi bộ Nguyễn Huệ | 200.000đ, one person | alone | art |

## Procedure

- **Who:** one team member, named in the results with whether they had seen the request before (`--seen yes`
  for whoever wrote the request table; prefer a member who did not).
- **Order:** alternate which mode goes first: odd ids agent first, even ids manual first, so the second run
  does not always benefit from the first.
- **Each run:** open `/itinerary` fresh (this starts the session), fill the request, plan in the mode, press
  Save. Nothing else in between; a run that is abandoned is left unsaved and is not in the table.
- **Repeating a request later (graders):** the form refuses a past day and the forecast covers 16 days, so
  move a date that has passed to the next day of the same weekday (r08: any public holiday still ahead, or
  drop the holiday); keep hours, start and budget, alone. Both runs are recorded the same way: they appear on
  `/admin/sessions` (observer or admin account in `ACCESS.md`) with their own session ids, opened and saved
  times and `elapsedMs`; pasting a session id into **Log hệ thống** (`/admin/logs`) shows its `plan session …`
  lines, kept 14 days.
- **After the 20 runs:** write down, for every request where the agent was slower than half the manual time or
  needed more edits, why (what the agent asked, what it got wrong, what was edited), in a JSON file
  `{"r04": "…"}`. Then `node scripts/manual-vs-agent.mjs --from <start> --to <end> --runner <name> --seen <yes|no>
  --why why.json` reads the sessions of that window (token from the environment, never committed) and their
  `plan session …` lines from `/admin/logs`, and writes the two sections below: both times per request,
  violations blocked, edits, the raw lines, the median of agent ÷ manual, the verdict against 0.5, and where
  the agent lost. It stops when a reason is missing; when the agent lost nowhere, it asks for the reason of
  the closest request.

## Results

Run by **Trương Thành Đạt** (had seen the requests before: yes), sessions opened between 2026-12-24T03:32:00Z and 2026-12-24T03:58:05Z.
Written by `scripts/manual-vs-agent.mjs` from `GET /admin/plan-sessions` (admin.md 5.17). Run on 24 Dec 2026 with the marking observer's session; the browser read
`/admin/plan-sessions` and `/admin/logs` from a local api (branch `main`) connected to the production database
(the deployed api does not answer a `localhost` origin) and the script read those responses back. The session
ids, times and edits match the `public.plan_sessions` rows of the production database.

**Limits of this run:** one person ran all twenty, had written the request table (seen: yes) and knew each manual
plan beforehand, so the manual times are a lower bound for a new user; the agent's time includes waiting for the
model (2–3 turns, 4–9 model calls per plan, token counts on each run's page). PR #100 was merged at 10:52 during the runs; its CD run
restarted the api from 03:55:15Z to 03:55:45Z (10:55:15–10:55:45 UTC+7), while r09's manual session (opened
03:55:16Z, saved 03:56:12Z) was open. Sessions live in the database, so its opened and saved times are intact; the
restart can only have made that one manual run slower. All other runs were on `b5e3399` (before 03:55:15Z) or
`0246119` (r10, after).

| Id | Agent (s) | Manual (s) | Agent ÷ manual | Blocked agent / manual | Edits agent / manual | Agent session | Manual session |
| --- | --- | --- | --- | --- | --- | --- | --- |
| r01 | 61.2 | 72.1 | 0.85 | 0 / 0 | 0 / 10 | `783af979-dc0c-4063-bbf7-5de1fe233c8c` | `760e9421-b341-4c65-b637-53d0e7f42f76` |
| r02 | 67.7 | 52.6 | 1.29 | 0 / 0 | 0 / 8 | `77db2f5c-fa6f-44de-bdfe-37737d046e79` | `e383f925-c0bf-477c-8b43-f1e299a0bf05` |
| r03 | 98.0 | 43.7 | 2.24 | 0 / 0 | 0 / 6 | `b42289e4-66cb-4fbd-aa79-dfb4fd736c9b` | `db75121e-2a80-4b45-acf9-f6ab263cbf48` |
| r04 | 80.7 | 40.7 | 1.98 | 0 / 0 | 1 / 6 | `8673ba88-3d57-4321-8ab4-e8e4009bc194` | `4fa19dcc-1e21-446c-ba4b-c83e03026fc8` |
| r05 | 58.1 | 46.4 | 1.25 | 0 / 0 | 0 / 7 | `77dcd6ec-92ce-4c42-9cb2-78a1b8386118` | `60e1e14b-a384-4a62-a1ca-ad24088330ff` |
| r06 | 56.6 | 52.0 | 1.09 | 0 / 0 | 0 / 9 | `e9743247-d4f0-4e3e-8703-55820a6ade4e` | `51ef8ccd-8faa-4ba1-920d-71fad578e304` |
| r07 | 105.1 | 74.9 | 1.40 | 0 / 0 | 0 / 12 | `8a1e1a36-e9b6-4f52-9d5b-23e298508e0b` | `50d890b8-3947-4923-9c9e-b57880fe6d28` |
| r08 | 56.9 | 47.9 | 1.19 | 0 / 0 | 0 / 7 | `f1840625-c4dd-4b4b-83fa-755c38c13fc1` | `dc8048f7-285d-4393-a07c-0a80f40b3229` |
| r09 | 74.8 | 55.3 | 1.35 | 0 / 0 | 0 / 6 | `fa3342c8-30ad-4a42-b2ea-2ec9d9d5f332` | `c28513dc-aab7-47c2-9f81-0297113d3fdc` |
| r10 | 46.2 | 55.9 | 0.83 | 0 / 0 | 0 / 6 | `cc1677a9-ccb3-4b5b-9a6a-9c56cb5d0761` | `8263a47b-a003-459e-88ad-4b16d46990f2` |

- Median of the ten agent ÷ manual ratios: **1.27** (target ≤ 0.5): **not met**.
- Median time to Save: agent 64.4 s, manual 52.3 s (ratio of medians 1.23).
- Requests where the agent did worse than the target or needed more edits: r01, r02, r03, r04, r05, r06, r07, r08, r09, r10 (explained in "Where the agent lost").

### Raw events

As `/admin/logs` returns them (camelCase, the stored copy of each api line); on the container's stdout the same
line also carries `"service":"atp-api"`.

```json
{"time":"2026-12-24T03:32:18.340298Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"783af979-dc0c-4063-bbf7-5de1fe233c8c"},"runId":null,"conversationId":null,"turn":null,"ids":["783af979-dc0c-4063-bbf7-5de1fe233c8c"]}
{"time":"2026-12-24T03:33:19.600115Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"d5835b96-ed6f-43c4-b9b8-c8c6b209366f","edits":0,"elapsed_ms":61194,"itinerary_id":"08869cb7-cbbd-4d1d-84e6-cca485f67644","mode":"agent","session_id":"783af979-dc0c-4063-bbf7-5de1fe233c8c","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["d5835b96-ed6f-43c4-b9b8-c8c6b209366f","08869cb7-cbbd-4d1d-84e6-cca485f67644","783af979-dc0c-4063-bbf7-5de1fe233c8c"]}
{"time":"2026-12-24T03:33:30.307015Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"760e9421-b341-4c65-b637-53d0e7f42f76"},"runId":null,"conversationId":null,"turn":null,"ids":["760e9421-b341-4c65-b637-53d0e7f42f76"]}
{"time":"2026-12-24T03:34:42.522781Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":10,"elapsed_ms":72147,"itinerary_id":"23eec4cd-5bca-4b19-8ea9-af8d8660c308","mode":"manual","session_id":"760e9421-b341-4c65-b637-53d0e7f42f76","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["23eec4cd-5bca-4b19-8ea9-af8d8660c308","760e9421-b341-4c65-b637-53d0e7f42f76"]}
{"time":"2026-12-24T03:37:35.656747Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"e383f925-c0bf-477c-8b43-f1e299a0bf05"},"runId":null,"conversationId":null,"turn":null,"ids":["e383f925-c0bf-477c-8b43-f1e299a0bf05"]}
{"time":"2026-12-24T03:38:28.152001Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":8,"elapsed_ms":52627,"itinerary_id":"1fc0e923-e560-44b0-94b1-ed18a0d85975","mode":"manual","session_id":"e383f925-c0bf-477c-8b43-f1e299a0bf05","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["1fc0e923-e560-44b0-94b1-ed18a0d85975","e383f925-c0bf-477c-8b43-f1e299a0bf05"]}
{"time":"2026-12-24T03:38:45.140194Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"77db2f5c-fa6f-44de-bdfe-37737d046e79"},"runId":null,"conversationId":null,"turn":null,"ids":["77db2f5c-fa6f-44de-bdfe-37737d046e79"]}
{"time":"2026-12-24T03:39:52.814731Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"a730730a-9636-47ea-844d-bd10908b1980","edits":0,"elapsed_ms":67700,"itinerary_id":"63a34c9e-fd18-4d32-ad0e-249b115fceb7","mode":"agent","session_id":"77db2f5c-fa6f-44de-bdfe-37737d046e79","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["a730730a-9636-47ea-844d-bd10908b1980","63a34c9e-fd18-4d32-ad0e-249b115fceb7","77db2f5c-fa6f-44de-bdfe-37737d046e79"]}
{"time":"2026-12-24T03:39:58.216955Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"b42289e4-66cb-4fbd-aa79-dfb4fd736c9b"},"runId":null,"conversationId":null,"turn":null,"ids":["b42289e4-66cb-4fbd-aa79-dfb4fd736c9b"]}
{"time":"2026-12-24T03:41:36.192186Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"a5f31028-65a4-4f0c-82dd-7eb391dce1b5","edits":0,"elapsed_ms":97961,"itinerary_id":"47fae438-cee3-4a6a-9643-cc6af3df3d3b","mode":"agent","session_id":"b42289e4-66cb-4fbd-aa79-dfb4fd736c9b","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["a5f31028-65a4-4f0c-82dd-7eb391dce1b5","47fae438-cee3-4a6a-9643-cc6af3df3d3b","b42289e4-66cb-4fbd-aa79-dfb4fd736c9b"]}
{"time":"2026-12-24T03:41:41.450712Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"db75121e-2a80-4b45-acf9-f6ab263cbf48"},"runId":null,"conversationId":null,"turn":null,"ids":["db75121e-2a80-4b45-acf9-f6ab263cbf48"]}
{"time":"2026-12-24T03:42:25.295591Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":6,"elapsed_ms":43704,"itinerary_id":"05a934e8-4ad3-4c62-8116-41d18b5cb108","mode":"manual","session_id":"db75121e-2a80-4b45-acf9-f6ab263cbf48","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["05a934e8-4ad3-4c62-8116-41d18b5cb108","db75121e-2a80-4b45-acf9-f6ab263cbf48"]}
{"time":"2026-12-24T03:42:40.875776Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"4fa19dcc-1e21-446c-ba4b-c83e03026fc8"},"runId":null,"conversationId":null,"turn":null,"ids":["4fa19dcc-1e21-446c-ba4b-c83e03026fc8"]}
{"time":"2026-12-24T03:43:21.619544Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":6,"elapsed_ms":40743,"itinerary_id":"8c0f80c1-2357-4b98-ab64-01729f07a9e8","mode":"manual","session_id":"4fa19dcc-1e21-446c-ba4b-c83e03026fc8","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["8c0f80c1-2357-4b98-ab64-01729f07a9e8","4fa19dcc-1e21-446c-ba4b-c83e03026fc8"]}
{"time":"2026-12-24T03:43:27.307224Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"8673ba88-3d57-4321-8ab4-e8e4009bc194"},"runId":null,"conversationId":null,"turn":null,"ids":["8673ba88-3d57-4321-8ab4-e8e4009bc194"]}
{"time":"2026-12-24T03:44:48.022626Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"fa45dd78-61ab-4bf0-99f2-0e0446e7553d","edits":1,"elapsed_ms":80716,"itinerary_id":"8a11c622-7b13-4a8d-b7d2-c479db8790ad","mode":"agent","session_id":"8673ba88-3d57-4321-8ab4-e8e4009bc194","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["fa45dd78-61ab-4bf0-99f2-0e0446e7553d","8a11c622-7b13-4a8d-b7d2-c479db8790ad","8673ba88-3d57-4321-8ab4-e8e4009bc194"]}
{"time":"2026-12-24T03:44:54.119058Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"77dcd6ec-92ce-4c42-9cb2-78a1b8386118"},"runId":null,"conversationId":null,"turn":null,"ids":["77dcd6ec-92ce-4c42-9cb2-78a1b8386118"]}
{"time":"2026-12-24T03:45:52.191729Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"2a3c04cd-05b0-431c-ba5c-65b1f48404e7","edits":0,"elapsed_ms":58074,"itinerary_id":"c538e3b5-5b04-4f6f-a4e8-343662168f1c","mode":"agent","session_id":"77dcd6ec-92ce-4c42-9cb2-78a1b8386118","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["2a3c04cd-05b0-431c-ba5c-65b1f48404e7","c538e3b5-5b04-4f6f-a4e8-343662168f1c","77dcd6ec-92ce-4c42-9cb2-78a1b8386118"]}
{"time":"2026-12-24T03:45:57.663628Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"60e1e14b-a384-4a62-a1ca-ad24088330ff"},"runId":null,"conversationId":null,"turn":null,"ids":["60e1e14b-a384-4a62-a1ca-ad24088330ff"]}
{"time":"2026-12-24T03:46:43.989199Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":7,"elapsed_ms":46421,"itinerary_id":"80d04a28-af51-45e6-a1bd-f284a28cf98a","mode":"manual","session_id":"60e1e14b-a384-4a62-a1ca-ad24088330ff","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["80d04a28-af51-45e6-a1bd-f284a28cf98a","60e1e14b-a384-4a62-a1ca-ad24088330ff"]}
{"time":"2026-12-24T03:46:49.670350Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"51ef8ccd-8faa-4ba1-920d-71fad578e304"},"runId":null,"conversationId":null,"turn":null,"ids":["51ef8ccd-8faa-4ba1-920d-71fad578e304"]}
{"time":"2026-12-24T03:47:41.623663Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":9,"elapsed_ms":51964,"itinerary_id":"b4d6bebc-26f5-4209-9d6c-a5f260e6c14c","mode":"manual","session_id":"51ef8ccd-8faa-4ba1-920d-71fad578e304","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["b4d6bebc-26f5-4209-9d6c-a5f260e6c14c","51ef8ccd-8faa-4ba1-920d-71fad578e304"]}
{"time":"2026-12-24T03:47:47.437386Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"e9743247-d4f0-4e3e-8703-55820a6ade4e"},"runId":null,"conversationId":null,"turn":null,"ids":["e9743247-d4f0-4e3e-8703-55820a6ade4e"]}
{"time":"2026-12-24T03:48:44.082548Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"fbe8ac67-2f3f-45e8-969a-66656fe7f819","edits":0,"elapsed_ms":56636,"itinerary_id":"aaf69958-fc82-4ba5-8ab8-25b7777eee13","mode":"agent","session_id":"e9743247-d4f0-4e3e-8703-55820a6ade4e","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["fbe8ac67-2f3f-45e8-969a-66656fe7f819","aaf69958-fc82-4ba5-8ab8-25b7777eee13","e9743247-d4f0-4e3e-8703-55820a6ade4e"]}
{"time":"2026-12-24T03:48:49.612671Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"8a1e1a36-e9b6-4f52-9d5b-23e298508e0b"},"runId":null,"conversationId":null,"turn":null,"ids":["8a1e1a36-e9b6-4f52-9d5b-23e298508e0b"]}
{"time":"2026-12-24T03:50:34.783098Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"1a2028bd-d696-45e8-ad2f-bcf149462cf5","edits":0,"elapsed_ms":105073,"itinerary_id":"b5c74577-9daf-41db-b8c7-20d1d4d02fab","mode":"agent","session_id":"8a1e1a36-e9b6-4f52-9d5b-23e298508e0b","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["1a2028bd-d696-45e8-ad2f-bcf149462cf5","b5c74577-9daf-41db-b8c7-20d1d4d02fab","8a1e1a36-e9b6-4f52-9d5b-23e298508e0b"]}
{"time":"2026-12-24T03:50:39.351408Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"50d890b8-3947-4923-9c9e-b57880fe6d28"},"runId":null,"conversationId":null,"turn":null,"ids":["50d890b8-3947-4923-9c9e-b57880fe6d28"]}
{"time":"2026-12-24T03:51:54.218409Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":12,"elapsed_ms":74923,"itinerary_id":"85c4c71e-ff70-4a2a-a432-b9ec68ea931c","mode":"manual","session_id":"50d890b8-3947-4923-9c9e-b57880fe6d28","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["85c4c71e-ff70-4a2a-a432-b9ec68ea931c","50d890b8-3947-4923-9c9e-b57880fe6d28"]}
{"time":"2026-12-24T03:52:00.052535Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"dc8048f7-285d-4393-a07c-0a80f40b3229"},"runId":null,"conversationId":null,"turn":null,"ids":["dc8048f7-285d-4393-a07c-0a80f40b3229"]}
{"time":"2026-12-24T03:52:48.007898Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":7,"elapsed_ms":47856,"itinerary_id":"f39a7fb0-9c2d-4cb8-bf66-b72837b3a98c","mode":"manual","session_id":"dc8048f7-285d-4393-a07c-0a80f40b3229","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["f39a7fb0-9c2d-4cb8-bf66-b72837b3a98c","dc8048f7-285d-4393-a07c-0a80f40b3229"]}
{"time":"2026-12-24T03:52:54.185840Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"f1840625-c4dd-4b4b-83fa-755c38c13fc1"},"runId":null,"conversationId":null,"turn":null,"ids":["f1840625-c4dd-4b4b-83fa-755c38c13fc1"]}
{"time":"2026-12-24T03:53:51.097993Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"39905485-c4e3-4f53-8a33-96a0aa6ceeb2","edits":0,"elapsed_ms":56923,"itinerary_id":"4ce80c07-3af6-4428-bb15-399280b82668","mode":"agent","session_id":"f1840625-c4dd-4b4b-83fa-755c38c13fc1","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["39905485-c4e3-4f53-8a33-96a0aa6ceeb2","4ce80c07-3af6-4428-bb15-399280b82668","f1840625-c4dd-4b4b-83fa-755c38c13fc1"]}
{"time":"2026-12-24T03:53:56.383711Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"fa3342c8-30ad-4a42-b2ea-2ec9d9d5f332"},"runId":null,"conversationId":null,"turn":null,"ids":["fa3342c8-30ad-4a42-b2ea-2ec9d9d5f332"]}
{"time":"2026-12-24T03:55:11.228217Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"10fd3fe4-5a1b-469b-9ce2-c99aef7391ab","edits":0,"elapsed_ms":74843,"itinerary_id":"350ca14b-8f4a-4af0-bc99-e5cddf22b0cd","mode":"agent","session_id":"fa3342c8-30ad-4a42-b2ea-2ec9d9d5f332","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["10fd3fe4-5a1b-469b-9ce2-c99aef7391ab","350ca14b-8f4a-4af0-bc99-e5cddf22b0cd","fa3342c8-30ad-4a42-b2ea-2ec9d9d5f332"]}
{"time":"2026-12-24T03:55:16.914758Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"c28513dc-aab7-47c2-9f81-0297113d3fdc"},"runId":null,"conversationId":null,"turn":null,"ids":["c28513dc-aab7-47c2-9f81-0297113d3fdc"]}
{"time":"2026-12-24T03:56:12.272784Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":6,"elapsed_ms":55278,"itinerary_id":"afcc70a8-ef7d-4591-8a2f-6409f10d0c71","mode":"manual","session_id":"c28513dc-aab7-47c2-9f81-0297113d3fdc","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["afcc70a8-ef7d-4591-8a2f-6409f10d0c71","c28513dc-aab7-47c2-9f81-0297113d3fdc"]}
{"time":"2026-12-24T03:56:17.702179Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"8263a47b-a003-459e-88ad-4b16d46990f2"},"runId":null,"conversationId":null,"turn":null,"ids":["8263a47b-a003-459e-88ad-4b16d46990f2"]}
{"time":"2026-12-24T03:57:13.587943Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"edits":6,"elapsed_ms":55859,"itinerary_id":"60fc9b03-7ca8-40f2-8457-6cb189a26cb9","mode":"manual","session_id":"8263a47b-a003-459e-88ad-4b16d46990f2","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["60fc9b03-7ca8-40f2-8457-6cb189a26cb9","8263a47b-a003-459e-88ad-4b16d46990f2"]}
{"time":"2026-12-24T03:57:18.971950Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session opened","fields":{"session_id":"cc1677a9-ccb3-4b5b-9a6a-9c56cb5d0761"},"runId":null,"conversationId":null,"turn":null,"ids":["cc1677a9-ccb3-4b5b-9a6a-9c56cb5d0761"]}
{"time":"2026-12-24T03:58:05.099184Z","level":"INFO","target":"atp_api::routes::sessions","message":"plan session saved","fields":{"conversation_id":"b888e55d-4fc1-4e6d-8c9e-0d5c6f73bf15","edits":0,"elapsed_ms":46227,"itinerary_id":"9011bf21-75ff-478e-ad4a-b2e9ae667e40","mode":"agent","session_id":"cc1677a9-ccb3-4b5b-9a6a-9c56cb5d0761","violations_blocked":0},"runId":null,"conversationId":null,"turn":null,"ids":["b888e55d-4fc1-4e6d-8c9e-0d5c6f73bf15","9011bf21-75ff-478e-ad4a-b2e9ae667e40","cc1677a9-ccb3-4b5b-9a6a-9c56cb5d0761"]}
```

## Where the agent lost

Reasons from the runner's notes (translated from Vietnamese), with the turn and model-call counts from each
run's trace on `/admin/agent` (conversation ids in the raw events).

- **r01**: agent 61.2 s against manual 72.1 s (0.85), edits 0 / 10, blocked 0 / 0. Why: faster than manual but above 0.5. No edit needed on the agent's plan; the manual run was fast because the runner had already worked out that plan (he wrote the request table).
- **r02**: agent 67.7 s against manual 52.6 s (1.29), edits 0 / 8, blocked 0 / 0. Why: the agent scheduled only 2 stops and finished at 10:30 in a 09:00–21:00 window; the extra time was waiting for 2 turns and 5 model calls (25,338 prompt tokens).
- **r03**: agent 98.0 s against manual 43.7 s (2.24), edits 0 / 6, blocked 0 / 0. Why: the agent asked for the hours again although the form already had them, so the request had to be sent a second time (5 model calls).
- **r04**: agent 80.7 s against manual 40.7 s (1.98), edits 1 / 6, blocked 0 / 0. Why: the agent scheduled one stop for five hours; **Dựng lại** (rebuild) once still gave one stop, and the runner made 1 edit (3 turns, 6 model calls).
- **r05**: agent 58.1 s against manual 46.4 s (1.25), edits 0 / 7, blocked 0 / 0. Why: no edit needed; the time went on waiting for the model (2 turns, 4 model calls) while the manual plan took 7 quick edits.
- **r06**: agent 56.6 s against manual 52.0 s (1.09), edits 0 / 9, blocked 0 / 0. Why: the agent scheduled 3 stops and finished at 16:00 in a 13:00–22:00 window (2 turns, 4 model calls).
- **r07**: agent 105.1 s against manual 74.9 s (1.40), edits 0 / 12, blocked 0 / 0. Why: a 2-day plan: the agent scored candidates and built the schedule in two turns (105 s); it chose the discounted tickets at the 3 museums by itself.
- **r08**: agent 56.9 s against manual 47.9 s (1.19), edits 0 / 7, blocked 0 / 0. Why: the agent scheduled 2 shows and no dinner on the holiday evening; no edit needed (5 model calls).
- **r09**: agent 74.8 s against manual 55.3 s (1.35), edits 0 / 6, blocked 0 / 0. Why: no edit needed; the time went on waiting for 5 model calls for a 4-hour morning, while the manual plan took 6 edits.
- **r10**: agent 46.2 s against manual 55.9 s (0.83), edits 0 / 6, blocked 0 / 0. Why: faster than manual but above 0.5. No edit needed, but the plan left long gaps between stops (9 model calls, 56,105 prompt tokens).
