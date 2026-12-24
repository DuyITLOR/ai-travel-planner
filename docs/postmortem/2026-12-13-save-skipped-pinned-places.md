# Post-mortem: Save accepted a schedule that dropped the places the user pinned

A real event in production (`https://ai-travel-planner.duyitlor.dev`), not a rehearsal. Times are UTC+7
(Asia/Ho_Chi_Minh) unless marked `Z` (UTC).

## 1. Summary

From 13 Dec 2026 19:53 to 15 Dec 2026 11:22, the backend's last validator run on Save did not know about
pinned places. The agent sent a schedule back for repair when a place the user pinned at the first
confirmation was missing, but after its 2 repair rounds it returned that schedule as a draft, and
`POST /itineraries` saved it, into a group too, because the pins were never part of the Save check.

## 2. Impact

- **Who could be affected:** any member who pinned a place in step 3 ("Chọn điểm"), got a draft with a red
  `pinned-missing` violation, and pressed Save; and the members of a group that plan was saved into.
- **For how long:** 39 h 29 min, from the CD deploy of `ee35289` (13 Dec 12:53:36Z; the merge of PR #49, which contains PR #48's merge `a5a0519`, which had no CD run of its own) to the deployment of
  PR #70 (15 Dec 04:22:53Z).
- **How many, and did a group see a wrong schedule:** no. A read-only query on the production database
  (23 Dec 2026, Supabase SQL editor; query in the appendix) found **2** itineraries with an agent
  conversation saved or edited in that window, and **0** of them miss a place pinned in their
  conversation's latest `selection` message; so 0 were in a group. Checked again on 24 Dec 2026 with a wider
  query (appendix, query 2): every agent itinerary whose life overlaps the window (created before its end and
  last changed after its start, so a plan saved in the window and edited later is counted too). It returns the
  same 2 plans, `65df6665` (alone) and `dda799b7` (in a group), saved 14 Dec 09:08 and 14:31 UTC+7 and never
  changed since, both **one day** long, both with their conversation, 0 pins missing. The query can only read
  the conversation stored with a plan, which is day 1's (`itineraries.conversation_id`; the chats of day 2 and
  later are not stored, `itineraries/pg.rs`), so it could miss a multi-day plan; there was none, so the result
  holds: **0 plans affected**. Limit: an itinerary deleted since then is not counted.
- The rule was in the brief (section 3: the user confirms the places; the plan keeps them), so the exposure
  was a broken guarantee, not a crash: nothing alerted, nothing failed.

## 3. Timeline

| Time (UTC+7) | Event | Evidence |
| --- | --- | --- |
| 13 Dec 15:28 | The agent contract gets the rule: a pinned place must be in the schedule, else `pinned-missing`. Only `docs/contract/agent.md` changes; `itineraries.md` (Save) does not. | commit `417d9ea` |
| 13 Dec 15:29 | Tests for the rule, on the agent path only (`apps/api/tests/agent_contract.rs`). | commit `b5efe07` |
| 13 Dec 15:34 | The rule in the agent: `agent/run.rs`, `agent/tools.rs`, `routes/agent.rs`. No change to `routes/itineraries.rs`. | commit `3cbb109` |
| 13 Dec 19:23 | PR #48 merged. | [PR #48](https://github.com/DuyITLOR/ai-travel-planner/pull/48), merge `a5a0519` |
| 13 Dec 19:53 | CD deploys `ee35289` (contains PR #48) to production: **start of exposure**. | [deployment run 49111227426](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/49111227426/job/151071212475), log line `2026-12-13T12:53:28.7540208Z [health] api {"status":"ok","uptimeSec":3,"commit":"ee35289","db":"connected"}`; status `success` 12:53:36Z |
| 15 Dec, between 00:00 and 09:32 | A trial grading of the deployment (88/100) reports that Save does not re-check pins. The report itself was a chat message and was not kept, so its exact time is not known; it falls after the last commit of 14 Dec (`29c50c7`, 23:40) and before the first commits of the session that fixed it (`bec75f3`, `7ad5580`, 09:32). | `AI-LOG.md`, entry "2026-12-15 — three findings of a grading", written up in commit `522ccf7` at 09:39, five minutes after the contract fix below had started |
| 15 Dec 09:34 | Contract: Save re-reads the pins of the plan's conversation; a missing one is `422 plan-rejected`. | commit `dde2273` |
| 15 Dec 09:35 | Failing test: 3 of its 5 cases answered 201/200 instead of 422. | commit `852a49b` (`apps/api/tests/itineraries_pins_contract.rs`) |
| 15 Dec 09:38 | Fix: Save reads `pinnedIds` from the caller's conversation (`PINNED_SQL`). | commit `39ef3b6` |
| 15 Dec 10:18 | Second gap found while checking the fix: a multi-day trip only re-checked day 1's chat. Contract. | commit `b7c8def` |
| 15 Dec 10:19 | Failing test for every day's conversation. | commit `7926dcc` (`apps/api/tests/itineraries_day_pins_contract.rs`) |
| 15 Dec 10:22 | Fix: Save checks each day's conversation; the web sends `days[].conversationId`. | commit `fe893ec` |
| 15 Dec 10:50–11:07 | CI green on the PR head `76765ea`, the new pin tests included. | [CI run 49458184707](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/49458184707), job `test`, log lines `2026-12-15T03:55:53.9401148Z … test s4_5_a_replace_checks_the_pins_of_every_day ... ok` and `2026-12-15T03:55:55.6540784Z … test s3_2_the_pins_come_from_the_server_not_from_the_body ... ok` |
| 15 Dec 11:07 | PR #70 merged. | [PR #70](https://github.com/DuyITLOR/ai-travel-planner/pull/70), merge `d22f1fd` |
| 15 Dec 11:22 | CD deploys `d22f1fd`: **resolved**. | [deployment run 49461807130](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/49461807130/job/152260441208), log line `2026-12-15T04:22:47.5487704Z [health] api {"status":"ok","uptimeSec":3,"commit":"d22f1fd","db":"connected"}`; status `success` 04:22:53Z |
| 23 Dec | Impact measured on the production database: 2 saved, 0 without a pin. | query in the appendix |
| 24 Dec | Impact checked again with plans edited after the window and their length: the same 2, both one day, 0 without a pin. A related gap for members editing multi-day plans found by reading the code (follow-up). | appendix, query 2 |

## 4. Detection

- **How:** not by our system. A trial grading run against the deployment found it on 15 Dec, about 37 hours
  after the exposure started. Nothing in production failed: Save answered `201`, so there was no error,
  no log line above `INFO`, and the draft's red warning looked like the designed "limit reached" path.
- **Would the criterion-3 alert catch it today?** No. Our alert (`turn-latency`, `docs/observability.md`)
  watches how long agent turns take; this fault was fast and silent. What catches it today is a test and
  a rule, not an alert: `itineraries_pins_contract.rs` and `itineraries_day_pins_contract.rs` fail on the
  old code, and Save runs `pinned-missing` itself. A save that is refused now leaves a `plan session
  rejected` log line with its rule codes (criterion 4 events, `docs/observability.md`), so a burst of
  refused saves is visible on the admin pages.

## 5. Root cause

1. **The symptom:** `POST /itineraries` stored a plan missing a pinned place.
2. **Why could Save do that?** Save runs the shared validator (`check_with` in `agent/validator.rs`) on
   the body, and the body has no pins: they live in the chat (`agent_messages`, `kind = 'selection'`,
   `payload.pinnedIds`). The rule needed data that only the agent's run had in memory
   (`3cbb109` touched `agent/run.rs`, `agent/tools.rs`, `routes/agent.rs` and nothing under
   `itineraries/`).
3. **Why was that not noticed when the rule was added?** The contract change `417d9ea` edited only
   `docs/contract/agent.md`. Our rule is contract-first, and the contract tests read the contract, so the
   Save contract (`itineraries.md`) had no line about pins and no test asked for one: `b5efe07` tests the
   agent path only. The gap was in the contract, so every check that follows the contract inherited it.
4. **Why could a pin-less draft reach Save at all?** By design: after 2 repair rounds the agent returns the
   best draft with a red warning (brief section 3) and the user may edit and Save. The backend's last
   validator run is the guard for exactly this path, and it was the one place the rule was missing.
5. **The second gap (found during the fix):** a multi-day trip keeps one chat per day, but the first fix
   only read the conversation of day 1 (`39ef3b6`), because `ItineraryInput` carried one
   `conversationId`. Fixed by `fe893ec` with `days[].conversationId`.

## 6. Fix

- Contract `dde2273`, `b7c8def`; tests `852a49b`, `7926dcc`; code `39ef3b6`, `fe893ec`; all in
  [PR #70](https://github.com/DuyITLOR/ai-travel-planner/pull/70).
- **Checked:** the new tests failed on the old code (3 of 5 answered 201/200 instead of 422) and pass on the
  fix; [CI run 49458184707](https://github.com/DuyITLOR/ai-travel-planner/actions/runs/49458184707) green; the
  pin query (`PINNED_SQL`) run on Postgres 17 against stub tables with the real column names returned the
  latest `selection` pins for the owner and `[]` for another user (AI-LOG, 15 Dec correction); by hand on
  the deployment: pin a place in step 3, remove it in step 6, Save → `422`, `pinned-missing`
  (PA3.md, criterion 3 table).

## 7. Follow-up

| Action | Owner | Status |
| --- | --- | --- |
| Save re-checks the pins of the plan's conversation | Lê Nhựt Duy | Done, `39ef3b6` |
| Save re-checks the pins of every day's conversation | Lê Nhựt Duy | Done, `fe893ec` |
| **Detection:** contract tests that fail when Save ignores pins (`itineraries_pins_contract.rs`, `itineraries_day_pins_contract.rs`) | Lê Nhựt Duy | Done, `852a49b`, `7926dcc` |
| **Detection:** each refused save logs `plan session rejected` with its rule codes, and the admin pages show sessions and violations by rule | Trương Thành Đạt | Done, `c42f26d` in [PR #99](https://github.com/DuyITLOR/ai-travel-planner/pull/99) (merge `382c40e`, deployed 24 Dec 07:44 UTC+7), released with `pa5`; test `apps/api/tests/plan_sessions_contract.rs` |
| A trip member editing a saved group plan is checked against the pins of the plan's stored conversation, not the editor's | Trương Thành Đạt | Done, `c42f26d` in [PR #99](https://github.com/DuyITLOR/ai-travel-planner/pull/99) (merge `382c40e`, deployed 24 Dec 07:44 UTC+7), released with `pa5` (`apps/api/src/routes/itineraries.rs`, the saver's pins; `docs/contract/itineraries.md` 4.5) |
| **Detection, same class of gap:** a trip member (not the saver) editing a multi-day group plan is checked against day 1's pins only: the edit keeps the stored conversation and drops `day_conversations` (`apps/api/src/routes/itineraries.rs`, step 7), and day 2+ chats are not stored. Found by reading the code on 24 Dec during the hand-in review, not seen on production (the impact query above found no multi-day agent plan in the window). Fix contract first (`itineraries.md` 4.5: store each day's conversation with the plan), then a failing test, then the code | Trương Thành Đạt | Open, due 7 Jan 2027 (no merge to `main` during marking, 25–31 Dec) |
| Review habit: a rule added to `agent.md` names every endpoint that must run it, or says why not; a line for it in the PR template | Lê Nhựt Duy | Open, due 7 Jan 2027 |

## Appendix: impact query (read-only, run 23 Dec 2026)

```sql
with saved as (
  select i.id, i.trip_id, i.created_at, i.updated_at,
    (select m.payload -> 'pinnedIds' from public.agent_messages m
      where m.conversation_id = i.conversation_id and m.kind = 'selection'
      order by m.id desc limit 1) as pins,
    (select array_agg(s.place_id) from public.itinerary_stops s where s.itinerary_id = i.id) as stops
  from public.itineraries i
  where i.conversation_id is not null
    and greatest(i.created_at, i.updated_at) between '2026-12-13 12:53:36+00' and '2026-12-15 04:22:53+00'
), missing as (
  select *, (select count(*) from jsonb_array_elements_text(coalesce(pins, '[]'::jsonb)) p
              where not (p = any(coalesce(stops, '{}')))) as missing_pins
  from saved
)
select count(*) as saved_agent_plans_in_window,
       count(*) filter (where missing_pins > 0) as saved_without_a_pin,
       count(*) filter (where missing_pins > 0 and trip_id is not null) as in_a_group
from missing;
-- 2 | 0 | 0
```

Query 2 (read-only, run 24 Dec 2026): agent plans whose life overlaps the window, with their length.

```sql
with w as (select '2026-12-13 12:53:36+00'::timestamptz s, '2026-12-15 04:22:53+00'::timestamptz e)
select left(i.id::text, 8) as id, i.day_count, i.trip_id is not null as in_group,
  i.conversation_id is not null as has_conv, i.created_at, i.updated_at,
  (select count(*) from jsonb_array_elements_text(coalesce((select m.payload -> 'pinnedIds'
     from public.agent_messages m where m.conversation_id = i.conversation_id and m.kind = 'selection'
     order by m.id desc limit 1), '[]'::jsonb)) p
   where not (p = any(coalesce((select array_agg(s.place_id) from public.itinerary_stops s
     where s.itinerary_id = i.id), '{}')))) as missing_pins
from public.itineraries i, w
where i.source = 'agent' and i.created_at <= w.e and i.updated_at >= w.s
order by i.created_at;
-- 65df6665 | 1 | false | true | 2026-12-14 02:08:38Z | 2026-12-14 02:08:38Z | 0
-- dda799b7 | 1 | true  | true | 2026-12-14 07:31:50Z | 2026-12-14 07:31:50Z | 0
```
