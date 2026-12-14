# Dev set run, 14 Dec 2026

The agent CLI (`apps/api/src/bin/agent_eval.rs`) on `eval/dev-set/requests.jsonl`, with the product
owners' `data/` and the dev set's frozen `weather.json` copied into it. Model: `gemini-3.5-flash-lite`
through Google's OpenAI-compatible endpoint, free tier (`LLM_GATEWAY_*` in `apps/api/.env`), one ranking
call per request; the model only orders the candidate places, code calls the tools in a fixed order and
a greedy scheduler places the times (brief section 5, fallback architecture). Run on December 14, 2026
at about 23:26 (UTC+7), with `AGENT_PROMPT_LOG` set. It replaces the run of December 10.

Why not `gemini-3.5-flash`: an earlier attempt the same evening got `429` on all 24 calls from the
team's first key (its Google project shows "Free tier unavailable"); with a second key
`gemini-3.5-flash` answered `503` (high demand) on every try, while `gemini-3.5-flash-lite` answered.

| File | What it is |
|---|---|
| `plans.jsonl` | one plan per request, as the CLI wrote it |
| `tool-log.jsonl` | every tool call, in order |
| `usage.jsonl` | tokens per request: `modelCalls`, `promptTokens`, `completionTokens`, `callsWithoutUsage` |
| `prompt-log.jsonl` | every request sent to the model, one JSON line each (`at`, `turn`, `conversationId`, `toolChoice`, `tools`, `messages`); 12 lines, no key, no header, no name or email |
| `eval-report.txt` | the output of `eval.mjs` on `plans.jsonl` and `tool-log.jsonl`, ends in `PASS` |
| `eval-summary.json` | the same, from `--json` |

Result: 12 plans, all 12 ranked by the model (12 model calls, 0 without usage), 0 plans over a cap or
the group total, 0 violations, 75/75 tool calls with the correct structure, p90 3.8 s, slowest plan
6.4 s, at most 10 tool calls in a plan. Tokens: 62,661 prompt + 1,865 completion in total; per plan a
mean of 5,222 input (4,806 to 5,507) and 155 output (63 to 243).

```bash
LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/dev/prompt-log.jsonl \
  cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin agent_eval -- \
  --data data --requests eval/dev-set/requests.jsonl --out runs/dev
node eval/eval.mjs --data data --requests eval/dev-set/requests.jsonl \
  --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl --json runs/dev/eval-summary.json
```

`--no-model` ranks the places by shared interests without calling a model; it also passes.

Limits of each request: at most 12 tool calls, by construction, and 90 seconds for the whole run.
The ranking call must be done by nine tenths of the 90 seconds, each model attempt bounded by 40
seconds and by the time left. When the time is up the CLI stops waiting for the model, ranks by
interests and still writes the plan; its line on stderr says `ranked by interests (deadline ...)`.
