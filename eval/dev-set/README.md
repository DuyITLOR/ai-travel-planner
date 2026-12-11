# AI Travel Planner — dev set

Published Thursday, December 10, 2026 (announced for Monday, December 7; that date no longer
applies). Use it for PA#3 criterion 5 and for the PA#4 eval gate. The held-out set the lecturer keeps
has the same format, other requests and other dates, and may include rainy hours.

## What is here

| File | What it is |
|---|---|
| `requests.jsonl` | 12 requests, `d01` to `d12`, format in the eval README (*Requests*) |
| `weather.json` | hourly chance of rain for December 14 to 22, 2026, frozen |

`eval.mjs` itself is one folder up, [`../eval.mjs`](../eval.mjs). Keep it and both files here byte for
byte as published; the PA#3 rubric compares them.

## How to run

1. Copy `weather.json` into your copy of the product owners' `data/` folder. Your agent's
   `get_weather` reads it from there, not from the live forecast.
2. Run your agent on `requests.jsonl` with that `data/` folder.
3. Score the run:

```bash
node eval.mjs --data data --requests dev-set/requests.jsonl \
  --plans <your run>/plans.jsonl --tools <your run>/tool-log.jsonl
```

The data is the product owners' `data/` at commit `50d277c` (December 9, 2026). Their version of
November 27 differs only in the photos and gives the same result.

## The requests

Every request has at least one plan that meets every rule: the lecturer checked each with a simple
planner and this `eval.mjs`. Each one is there for a reason:

| Request | Date(s) | Who and budget | What it checks |
|---|---|---|---|
| `d01` | Mon Dec 14 | one person, 300,000 | several museums are closed on Mondays |
| `d02` | Sat Dec 19 | one person, 150,000 | a small budget over a long day |
| `d03` | Tue Dec 15 | three people, caps 200,000 / 400,000 / none, total 900,000 | the lowest cap binds everyone; Đầm Sen water park is closed on Tuesdays |
| `d04` | Sat Dec 19 and Sun Dec 20 | four people, no caps, total 1,600,000 | two days, the group total only |
| `d05` | Fri Dec 18, 17:00–23:30 | one person, 600,000 | evening and night places, some open past midnight |
| `d06` | Wed Dec 16, 07:00–12:00 | two people, caps 250,000 each | a short morning; many places open late |
| `d07` | Thu Dec 24 | one person, 500,000 | outside the 7-day forecast window, so the rain rule does not apply |
| `d08` | Sun Dec 20 | five people, caps 100,000 / 150,000 / none / none / none | a large group and a very low cap |
| `d09` | Thu Dec 17, 13:00–22:00 | one person, 350,000 | starts in District 4, at a street food place that opens at 14:00 |
| `d10` | Mon Dec 14 and Tue Dec 15 | one person, 700,000 | art and history over two days with Monday and Tuesday closures |
| `d11` | Sat Dec 19, 17:00–22:00 | two people, total 2,000,000 | shows with a fixed time and an expensive ticket |
| `d12` | Fri Dec 18, 07:30–11:30 | one person, 100,000 | four hours, from District 5 |

All requests have `asOf` December 14, 2026, so the forecast window is December 14 to 20.

## About the weather

`weather.json` is the Open-Meteo forecast (CC BY 4.0) for central Ho Chi Minh City, downloaded once on
December 9, 2026 and frozen. December is the dry season: **no hour in it is above 60%** (the highest is
59% on December 14 at 16:00), so the dev set never refuses an outdoor place for rain. Your agent must
still follow the rain rule; test it on cases of your own, with a copy of `weather.json` that you change
in a separate folder, never in `data/`.
