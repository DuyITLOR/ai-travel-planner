# Dev set run, 15 Dec 2026

The agent CLI (`apps/api/src/bin/agent_eval.rs`) on `eval/dev-set/requests.jsonl`, with the product
owners' `data/` and the dev set's frozen `weather.json` copied into it. Model: `gemini-3.5-flash-lite`
through Google's OpenAI-compatible endpoint, free tier (`LLM_GATEWAY_*` in `apps/api/.env`), one ranking
call per request; the model only orders the candidate places, code calls the tools in a fixed order and
a greedy scheduler places the times (brief section 5, fallback architecture). Run on December 15, 2026
at 09:59 (UTC+7), with `AGENT_PROMPT_LOG` set. It replaces the run of December 14, whose prompts listed
131 to 149 of the 150 places: `search_places` now answers at most 30 places, those open that day within
the hours whose cheapest item fits the per-member budget, most interests shared with the members first
(`docs/contract/agent.md` 4.9), so each ranking prompt lists 30 places.

Why not `gemini-3.5-flash`: on the evening of December 14 an attempt got `429` on all 24 calls from the
team's first key (its Google project shows "Free tier unavailable"); with a second key
`gemini-3.5-flash` answered `503` (high demand) on every try, while `gemini-3.5-flash-lite` answered.

| File | What it is |
|---|---|
| `plans.jsonl` | one plan per request, as the CLI wrote it |
| `tool-log.jsonl` | every tool call, in order |
| `usage.jsonl` | tokens per request: `modelCalls`, `promptTokens`, `completionTokens`, `callsWithoutUsage` |
| `prompt-log.jsonl` | every request sent to the model, one JSON line each (`at`, `turn`, `conversationId`, `toolChoice`, `tools`, `messages`); 12 lines, no key, no header, no name or email |
| `eval-report.txt` | the output of `eval.mjs` on `plans.jsonl` and `tool-log.jsonl`, ends in `PASS`; run in a `node:22-alpine` container with the repository mounted at `/repo`, so its header names `/repo/...` and no local path (the eval prints absolute paths) |
| `eval-summary.json` | the same, from `--json` |

Result: 12 plans, all 12 ranked by the model (12 model calls, 0 without usage), 0 plans over a cap or
the group total, 0 violations, 75/75 tool calls with the correct structure, p90 5.1 s, slowest plan
7.4 s, at most 10 tool calls in a plan. Tokens: 15,088 prompt + 1,554 completion in total; per plan a
mean of 1,257 input (1,179 to 1,371) and 130 output (63 to 183), against 5,222 and 155 in the run of
December 14.

```bash
rm -f runs/dev/prompt-log.jsonl   # the prompt log is appended to
LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/dev/prompt-log.jsonl \
  cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin agent_eval -- \
  --data data --requests eval/dev-set/requests.jsonl --out runs/dev
docker run --rm -v "$PWD":/repo -w /repo node:22-alpine node eval/eval.mjs --data data \
  --requests eval/dev-set/requests.jsonl --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl \
  --json runs/dev/eval-summary.json > runs/dev/eval-report.txt
```

Without Docker, `node eval/eval.mjs` with the same arguments gives the same result; only the paths in
the header differ.

`--no-model` ranks the places by shared interests without calling a model; it also passes.

Limits of each request: at most 12 tool calls, by construction, and 90 seconds for the whole run.
The ranking call must be done by nine tenths of the 90 seconds, each model attempt bounded by 40
seconds and by the time left. When the time is up the CLI stops waiting for the model, ranks by
interests and still writes the plan; its line on stderr says `ranked by interests (deadline ...)`.
