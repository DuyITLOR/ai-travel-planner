-- Trace của mỗi lượt Agent (docs/contract/agent.md 4.10): một dòng cho mỗi lượt 4.1 hay 4.2, với các bước
-- (gọi model, gọi tool, chạy bộ luật, vòng sửa) trong `steps`. Admin đọc qua api (docs/contract/admin.md
-- 5.11, 5.12).
--
-- Ai ghi và đọc: chỉ api (role postgres, chủ bảng nên không bị RLS chặn), sau `require_admin` khi đọc.
-- Không có chữ người dùng gõ hay prompt trong bảng này: chỉ id, tên tool, thời gian, số token và mã luật.

create table public.agent_runs (
  id                uuid primary key,
  conversation_id   uuid not null references public.agent_conversations (id) on delete cascade,
  -- Tin Agent kết thúc lượt; null khi tin đó không lưu được (hoặc đã bị xoá).
  message_id        bigint references public.agent_messages (id) on delete set null,
  user_id           uuid not null references auth.users (id) on delete cascade,
  turn              text not null check (turn in ('suggest', 'schedule')),
  started_at        timestamptz not null,
  elapsed_ms        integer not null check (elapsed_ms >= 0),
  tool_calls        integer not null check (tool_calls >= 0),
  model_calls       integer not null check (model_calls >= 0),
  repair_rounds     integer not null check (repair_rounds >= 0),
  prompt_tokens     integer not null check (prompt_tokens >= 0),
  completion_tokens integer not null check (completion_tokens >= 0),
  -- Chuỗi mở: question, candidates, complete, draft, timeout, agent-failed, ...
  outcome           text not null check (char_length(outcome) between 1 and 40),
  -- Tên model của gateway lúc lượt chạy; null khi không cấu hình.
  model             text check (model is null or char_length(model) between 1 and 200),
  steps             jsonb not null check (jsonb_typeof(steps) = 'array')
);

create index agent_runs_conversation_id_started_at_idx
  on public.agent_runs (conversation_id, started_at);

-- ---------- quyền ----------
-- Không policy nào: client không đọc hay ghi được bảng này.
alter table public.agent_runs enable row level security;

revoke all on public.agent_runs from anon, authenticated;
