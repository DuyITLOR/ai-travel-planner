# Tokens per plan

`usage.jsonl` of `agent_eval` on the 12 dev-set requests, December 13, 2026: one line per request,
`modelCalls`, `promptTokens` and `completionTokens` as the gateway reported them, and
`callsWithoutUsage` for answers without a `usage` (an error, then the plan is ranked by interests).

- `gemini-3.5-flash.usage.jsonl`: Google's OpenAI-compatible endpoint; 3 of 12 requests got an answer,
  the rest met 503, 429 or a timeout.
- `qwen3.6-27b.usage.jsonl`: a self-hosted Qwen behind an OpenAI-compatible gateway; 12 of 12.

The plans of these runs are not committed; the evaluated run is [`../dev/`](../dev/). Re-run:

```bash
cd apps/api
cargo run --release --bin agent_eval -- --data ../../data \
  --requests ../../eval/dev-set/requests.jsonl --out ../../runs/tokens/out
```
