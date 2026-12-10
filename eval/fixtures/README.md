# THIS IS NOT THE DEV SET. EVERYTHING IN THIS FOLDER IS FICTIONAL.

**Every place, opening hour, price, travel time and rain figure here is invented.** The names start
with `FIXTURE` so that nobody mistakes them for real places. Nobody checked anything, because there is
nothing to check. Do not use this data in your product, do not tune your agent on it, and do not
quote it as a result.

This folder exists for one reason: to try `eval.mjs` and see the formats in action before the real
data is published.

- The 150 checked places: published by the product owners on November 27, 2026, in their repository's `data/`.
- The dev set: [`../dev-set/`](../dev-set/README.md), published on Thursday, December 10, 2026 (announced for Monday, December 7; that date no longer applies).

A `PASS` here means that your files have the right format. It says nothing about your agent.

`eval.mjs` reads `"fictional": true` from `dataset.json` and prints a warning on every run.

## What is here

| File | What it is |
|---|---|
| `dataset.json` | marks this folder as fictional |
| `places.json` | 11 invented places: 8 usable, and 3 that cannot be candidates (`p09` has no hours, `p10` no menu, `p11` no ticket price) |
| `menu.json` | 30 invented items |
| `travel.json` | 2 invented starting points and the 11 places. `p02` to `p01` takes 14 minutes and the way back 10, on purpose |
| `weather.json` | invented rain for Dec 12, 13 and 14, 2026, with values chosen to sit on the 60% boundary |
| `requests.jsonl` | 6 requests: individual, group with caps, group with no caps, and dates inside and outside the forecast |
| `example/` | one request with a plan and a tool log that pass. The README's quick start runs this |

The dates are not a promise about anything. They are only there to fall on the weekdays and forecast
days the tests need.
