# Agent against manual mode, on 10 requests

Brief section 3, fourth target: the agent gets to a saved schedule with no violations in **at most half** the
time a person takes in manual mode. This file measures it on the deployment
(`https://ai-travel-planner.duyitlor.dev`), with times read from our own system, not a stopwatch.

> **Status:** the method, the requests and the tooling are ready. The runs have not been done yet; the
> results section is filled by `scripts/manual-vs-agent.mjs` from the recorded sessions after the runs. No
> number below is estimated.

## How a time is measured

A **planning session** starts when `/itinerary` is opened for a new request and ends when Save succeeds
(`docs/contract/itineraries.md` 4.8, `docs/observability.md` "Planning sessions"):

- `POST /plan-sessions` when the page opens → log line `plan session opened` (`session_id`, time).
- Every live check of a draft that finds violations → `plan session check` (`violations`).
- Every Save refused by the validator → `plan session rejected` (`violations`, rule codes).
- The Save that succeeds → `plan session saved` (`session_id`, `mode` = `agent` or `manual`, `elapsed_ms`,
  `edits`, `violations_blocked`, `itinerary_id`, `conversation_id`).

`elapsed_ms` is computed by the server from its own two timestamps (opened → saved). The same rows are on the
admin page **Phiên lập lịch** (`/admin/sessions`, admin.md 5.17), which the graders can open with the admin
account in `ACCESS.md`.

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
  `{"r04": "…"}`. Then `node scripts/manual-vs-agent.mjs --from <start> --to <end> --runner <name> --seen no
  --why why.json` reads the sessions of that window (token from the environment, never committed) and their
  `plan session …` lines from `/admin/logs`, and writes the two sections below: both times per request,
  violations blocked, edits, the raw lines, the median of agent ÷ manual, the verdict against 0.5, and where
  the agent lost. It stops when a reason is missing; when the agent lost nowhere, it asks for the reason of
  the closest request.

## Results

_Not run yet._

## Where the agent lost

_Written by the script after the runs: every request where the agent was slower than the target or needed more
edits, with its numbers and the reason given in `--why`._
