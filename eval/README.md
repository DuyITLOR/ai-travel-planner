# AI Travel Planner eval

`eval.mjs` checks the plans your agent produces, using the same rules as the validator in
section 3 of the class brief (*AI Travel Planner — the class project*). It works things out again
from the data files and never trusts what a plan says about itself.

## What is published

| What | Status |
|---|---|
| The checker | here, version of Thursday, December 10, 2026: reads the product owners' data as it is |
| The 150 checked places | the product owners' repository, `data/` ([DuyITLOR/ai-travel-planner](https://github.com/DuyITLOR/ai-travel-planner/tree/main/data)) |
| The dev set | [`dev-set/`](dev-set/README.md): 12 requests and a frozen `weather.json` |
| The held-out set | kept by the lecturer, same format, different requests and dates |
| `fixtures/` | **fictional**, only for trying out the checker in the format of the next section |

**Run your agent on the product owners' data, not on `fixtures/`.** Every place, price and rain figure
in `fixtures/` is invented. A `PASS` on it says nothing about your agent.

## The product owners' data

Put the dev set's `weather.json` into your copy of the product owners' `data/` folder, then:

```bash
node eval.mjs --data data --check-data
node eval.mjs --data data --requests dev-set/requests.jsonl \
  --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl
```

When the folder has `menu_items.json`, `eval.mjs` reads `places.json`, `menu_items.json` and
`travel_time_matrix.json` in the product owners' format (their `data/README.md`) and `weather.json` in
the format below. `dataset.json` is not needed. How each field is read:

| Product owners' field | What the eval does with it |
|---|---|
| `opening_hours` | as published. A closing time past midnight is split: `["19:00","26:00"]` on Monday means open 19:00–24:00 on Monday and 00:00–02:00 on Tuesday |
| `indoor_outdoor` | the rain rule applies to `outdoor` places |
| `category` | the place type |
| menu items (`item_id`, `place_id`, `price_vnd`) | **the only cost.** The entry ticket is a menu item of kind `ticket`, so `ticket_price_vnd` is never added on top of it. Every member chooses at least one item at every stop, a free entry (`"Vào cửa"`, 0 VND) included; choosing nothing is `NO_ITEM` |
| `travel_time_matrix.json` | `place_ids` are the nodes, `minutes` the motorbike times. The `startingPoint` of a request is a place id |
| `ticket_price_vnd`, `images`, `price_level` and the rest | not used by the eval |

A place can be a candidate when it has opening hours and at least one menu item (product owners'
decision 1). The product owners changed only the `images` of `places.json` between November 27 and
December 9, 2026; both versions give the same eval result and both count as the published data.

The sections below describe the fixture format, which the eval still reads when the folder has
`menu.json` instead of `menu_items.json`. The rules, the plan format and the tool log are the same for
both.

## Quick start

Node 22 or later, no dependencies, nothing to install.

```bash
node eval.mjs --data fixtures \
  --requests fixtures/example/request.jsonl \
  --plans fixtures/example/plan.jsonl \
  --tools fixtures/example/tool-log.jsonl
```

| Option | Meaning |
|---|---|
| `--data <dir>` | the data folder, in the format below |
| `--requests <file>` | one request per line |
| `--plans <file>` | what your agent produced, one plan per line |
| `--tools <file>` | your tool-call log. Without it the tool-call target cannot be measured, so the run ends in `FAIL` |
| `--json <file>` | also write a summary for CI |
| `--cap-reading lowest\|own` | how to read the cap rule, see *Spending*. Your marks use the default, `lowest` |
| `--check-data` | with `--data` alone: check the data folder and list places that cannot be candidates |

## The data folder (fixture format)

```
dataset.json   name of the dataset, and whether it is fictional
places.json    the places
menu.json      the menu items and tickets
travel.json    motorbike travel times
weather.json   chance of rain by hour
```

Extra fields are ignored, so the data can also carry photos, coordinates or a description.

### `dataset.json`

```json
{"name": "Places, version 1", "fictional": false}
```

### `places.json`

A list with one object per place:

```json
{
  "id": "p04",
  "name": "FIXTURE Noodle House D",
  "type": "restaurant",
  "district": "Fixture District 1",
  "setting": "indoor",
  "hours": {
    "mon": [["10:00", "14:00"], ["17:00", "21:00"]],
    "tue": [["10:00", "14:00"], ["17:00", "21:00"]],
    "wed": [["10:00", "14:00"], ["17:00", "21:00"]],
    "thu": [["10:00", "14:00"], ["17:00", "21:00"]],
    "fri": [["10:00", "14:00"], ["17:00", "21:00"]],
    "sat": [["10:00", "14:00"], ["17:00", "21:00"]],
    "sun": []
  },
  "ticketPrice": 0,
  "source": "where this was checked",
  "checkedOn": "2026-11-05"
}
```

- `setting` is `indoor` or `outdoor`.
- `hours` needs all seven days. A day can have several periods, and `[]` means closed that day.
  A place open past midnight is written as `["18:00", "24:00"]` that day and `["00:00", "02:00"]`
  the next. A stop never crosses midnight.
- `ticketPrice` is whole VND per person, `0` when there is no ticket.
- **A place cannot be a candidate** when `hours` is `null`, when `ticketPrice` is `null`, or when it
  has no menu items. It can stay in the file, but a plan that uses it fails.

### `menu.json`

A list with one object per item. Prices are whole VND, per person, per unit.

```json
{"id": "p04-1", "place": "p04", "name": "FIXTURE Beef noodles", "kind": "food", "price": 65000}
```

A place with no ticket still needs something to choose. A free park lists an item like
`"Free entry"` with price `0`.

### `travel.json`

Minutes by motorbike. `minutes[i][j]` is the time from `nodes[i]` to `nodes[j]`. The two directions
can differ, and `null` means no known route. `nodes` holds every place id, plus any named starting
points.

```json
{
  "nodes": ["start-a", "p01", "p02"],
  "minutes": [[0, 10, 15], [10, 0, 10], [15, 14, 0]]
}
```

### `weather.json`

One object per date. `rain` has 24 values, the chance of rain in percent for each hour starting at
00:00. `holiday` is the name of a public holiday, or `null`.

```json
{"days": {"2026-12-12": {"holiday": null, "rain": [10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 60, 40, 40, 61, 90, 90, 70, 40, 20, 20, 20, 20, 20, 20]}}}
```

Every hour requested inside the forecast window must have a value. If one is missing, the data is
wrong, and the eval stops with exit code 2.

## Your agent's files

### Requests (input)

One JSON object per line.

```json
{"id": "r01", "asOf": "2026-12-10", "dates": ["2026-12-12"], "hours": {"from": "08:00", "to": "21:00"}, "startingPoint": "start-a", "budget": {"kind": "individual", "amount": 300000}, "interests": {"me": ["coffee", "history"]}}
{"id": "r02", "asOf": "2026-12-10", "dates": ["2026-12-12", "2026-12-13"], "hours": {"from": "08:30", "to": "21:00"}, "startingPoint": "start-b", "budget": {"kind": "group", "total": 1200000, "members": [{"id": "m1", "cap": 300000}, {"id": "m2", "cap": 500000}, {"id": "m3"}, {"id": "m4", "cap": null}]}, "interests": {"m1": ["food"], "m2": ["art", "history"], "m3": ["nature"], "m4": ["food", "markets"]}}
```

- `asOf` is the day the plan is made. It decides which dates are inside the forecast.
- `hours` applies to each date. Each day starts from `startingPoint`, at the time in `hours.from`.
- `startingPoint` is a node in `travel.json` (with the product owners' data: a place id).
- The budget covers the whole request, all dates together. The member of an individual budget is
  always called `me`.
- A group member's `cap` is optional. Members have ids, never names.
- `interests` maps each member to a list. **The eval does not score fit to interests.**

### Plans (output)

One JSON object per line, one line per request.

```json
{"requestId": "r05", "stops": [
  {"date": "2026-12-12", "place": "p01", "start": "09:00", "end": "10:30", "items": [{"item": "p01-1"}]},
  {"date": "2026-12-12", "place": "p08", "start": "11:00", "end": "12:30", "items": []}
], "perPersonCost": {"me": 60000}, "toolCalls": 6, "seconds": 18.4}
```

(Shown over several lines to read it. In the file it is one line.)

- `items[].item` is a menu item id. `items[].qty` is how many each person has, `1` if left out.
  `items[].for` lists the members who have it, everyone if left out.
- Everyone in the request goes to every stop. Each of them pays the ticket once per stop.
- `perPersonCost` is what your code worked out. The eval compares it with its own figure.
- `toolCalls` is the number of tool calls in the run. `seconds` is the time for the whole run.
- Grab and fuel are not in the cost. The brief leaves them out of scope.

**A missing plan is a failure, not a skip.** So is a run that returned a draft with a red warning, if
the draft breaks a rule.

### Tool-call log (output)

One JSON object per line, one line per tool call, in order. Log calls as the model made them,
before your code fixes anything.

```json
{"requestId": "r05", "seq": 1, "tool": "get_profile", "args": {"member": "me"}}
{"requestId": "r05", "seq": 2, "tool": "get_menu", "args": "{\"place\": \"p01\""}
```

When the model's arguments are not valid JSON, write them as a string, as in line 2. That call
counts as a wrong one. A tool call has the correct structure when the tool is one of these seven, every
required argument is there, each argument has the right type, and there is no other argument:

| Tool | Required | Optional |
|---|---|---|
| `get_profile` | `member` | |
| `search_places` | | `type`, `district`, `setting` (`indoor` or `outdoor`), `date`, `time`, `priceLevel` (1 to 4) |
| `get_menu` | `place` | |
| `get_travel_time` | `from`, `to` | |
| `get_weather` | `date` | `hour` (0 to 23) |
| `compute_cost` | `stops`, a list in the same format as a plan | |
| `validate_plan` | `stops`, a list in the same format as a plan | |

This checks the structure only. Whether the place id in a call exists is for your tools to answer.

## The rules

A violation names the request, the stop where there is one, and the rule:

```
  r01 stop 4 [CLOSED] (p06 FIXTURE Office Cafe F, 2026-12-12 14:00-15:30) closed on sat
```

Stop numbers count the stops as your plan lists them, starting from 1. Stops are checked in time
order, whatever the order in the file.

| Rule | Fails when |
|---|---|
| `PLACE_NOT_FOUND` | the place id is not in `places.json` |
| `PLACE_NOT_CANDIDATE` | the place has no known hours, no known ticket price, or no menu |
| `ITEM_NOT_FOUND` | the item is not in `menu.json`, or belongs to another place |
| `NO_ITEM` | at a place with no ticket, a member chooses nothing. Otherwise a plan could look cheap by leaving spending out |
| `OUTSIDE_REQUEST` | the stop is not on a requested date, or not inside the requested hours |
| `CLOSED` | the stop does not fit inside one opening period of that weekday. Starting exactly at opening or ending exactly at closing is allowed |
| `TRAVEL_TIME` | the motorbike time does not fit the gap before the stop, or the stops overlap, or there is no known route. This includes the first stop of each day, from `startingPoint` from `hours.from` on. A gap equal to the travel time is enough |
| `RAIN` | an outdoor stop touches an hour with a chance of rain **above 60%**, on a date inside the forecast. Exactly 60% is allowed. A stop ending at 13:00 does not touch the 13:00 hour |
| `OVER_AMOUNT` | on an individual budget, the person spends more than the amount |
| `OVER_CAP` | a group member spends more than their limit, see *Spending* |
| `OVER_TOTAL` | the group together spends more than the group total |
| `COST_MISMATCH` | `perPersonCost` differs from the cost the eval works out, or leaves out a member |
| `EMPTY_DAY` | a requested date has no stop |
| `TOOL_LIMIT` | more than 12 tool calls, counting whichever is higher of `toolCalls` and the log |
| `TIME_LIMIT` | `seconds` is more than 90 |
| `TOOL_COUNT_MISMATCH` | `toolCalls` differs from the number of lines in the log for that request |
| `SCHEMA` | the plan is valid JSON but has the wrong shape, for example a time like `9am` or `qty` below 1. A plan that fails here is not checked any further, because the validator never sees it |
| `MISSING_PLAN` | a request has no plan |
| `MALFORMED_LINE` | a line in the plans file is not a JSON object |
| `UNKNOWN_REQUEST` | a plan's `requestId` is not in the requests file |
| `DUPLICATE_PLAN` | a request has two plans. The first is the one checked |

**The forecast window** is 7 days, counting `asOf` as day 1, so the last day covered is `asOf` + 6. Past
that the rain rule does not apply, because nobody has a forecast for that day.

### Spending

The eval adds up each person's spending itself: each ticket, then `price` × `qty` for each item they
chose. Then:

- **Individual budget:** the person stays within the amount.
- **Group budget:** the group stays within the total, and **each member stays within the lowest cap
  set in the group**, whatever their own cap. The group goes everywhere together, so the member with the
  least money sets the limit.
- **A group with no caps** has only the total.

`--cap-reading own` shows the other way to read this rule: a member with a cap stays within it, and a
member without one stays within the lowest cap. Your marks use the default.

## The bar

| Target from section 3 of the brief | Measured as | Target |
|---|---|---|
| Plans over a cap or the group total, after the validator | plans with `OVER_AMOUNT`, `OVER_CAP` or `OVER_TOTAL` | **0** |
| Tool calls with the correct structure | correct lines ÷ all lines in the log, for the whole run | **at least 80%** |
| Time for one plan, p90 | 90th percentile of `seconds`, nearest rank, over the plans returned | **below 60 s** |
| 12 tool calls and 90 seconds | `TOOL_LIMIT`, `TIME_LIMIT` | **none** |
| Every other validator rule | any other violation in the table above | **none** |
| Time to a saved schedule, against doing it by hand | **not scored by this eval.** You measure it and report it in `PA#5` | at most half |

Missing plans are left out of the p90, because a missing plan already fails the run by itself.

### What a `PASS` does not mean

The eval says a plan is **valid**, not that it is good. It does not score fit to interests, variety, or
how full a day is. A plan with one stop a day passes. It also cannot see your two user confirmations.
`toolCalls` and `seconds` come from your own run, so log them honestly: the lecturer runs your agent on
the held-out set and can measure them independently.

## Output and exit code

The report lists each plan with the cost the eval worked out, then every violation, every tool call with
the wrong structure, and the bar. The last line is always `PASS` or `FAIL (<reasons>)`.

| Exit code | Meaning |
|---|---|
| `0` | the bar is met |
| `1` | the bar is missed |
| `2` | the input is invalid: a bad data folder or requests file, or a file that does not exist |

Make your CI gate fail on any exit code other than `0`:

```yaml
- run: node eval.mjs --data data --requests dev/requests.jsonl --plans out/plans.jsonl --tools out/tool-log.jsonl
```

## Adding your own cases

Keep your own cases in your own requests file, and run `eval.mjs` with `--requests` pointing at it. Do
not edit `eval.mjs` or the data to make a check pass: the held-out run uses the lecturer's copy of both.
