-- Log, kế hoạch và giới hạn của mỗi lượt Agent (docs/contract/agent.md 4.10), và lịch sử alert của SLO
-- (agent.md 4.11). Admin đọc qua api (docs/contract/admin.md 5.12, 5.13, 5.14).
--
-- Ai ghi và đọc: chỉ api (role postgres, chủ bảng nên không bị RLS chặn), sau `require_admin` khi đọc.
-- Không có chữ người dùng gõ, tên hay email: log của lượt chỉ có id, tên, thời gian, số đếm và mã luật.

alter table public.agent_runs
  -- Kế hoạch thứ mấy của cuộc (agent.md 4.4), từ 0; null với lượt ghi trước bản này.
  add column plan_seq  integer check (plan_seq is null or plan_seq >= 0),
  -- Giới hạn đã dừng lượt: tool-calls, deadline, repairs, plan-spent, server-schedule, ... (chuỗi mở).
  add column limit_hit text check (limit_hit is null or char_length(limit_hit) between 1 and 40),
  -- Các dòng log của lượt, tối đa 200, mỗi giá trị tối đa 2 KiB (api cắt bớt).
  add column logs      jsonb not null default '[]'::jsonb check (jsonb_typeof(logs) = 'array');

-- Dashboard (admin.md 5.13) và SLO (agent.md 4.11) đọc theo cửa sổ thời gian.
create index agent_runs_started_at_idx on public.agent_runs (started_at);

create table public.agent_alerts (
  id              uuid primary key default gen_random_uuid(),
  -- Chuỗi mở; bản này chỉ có turn-latency.
  rule            text not null check (char_length(rule) between 1 and 40),
  fired_at        timestamptz not null,
  resolved_at     timestamptz check (resolved_at is null or resolved_at >= fired_at),
  value_percent   double precision not null check (value_percent >= 0 and value_percent <= 100),
  target_percent  integer not null check (target_percent between 1 and 100),
  turn_seconds    integer not null check (turn_seconds > 0),
  window_minutes  integer not null check (window_minutes > 0),
  turns_in_window integer not null check (turns_in_window >= 0),
  -- Lượt làm alert bắn. Không khoá ngoại: lịch sử alert còn lại khi cuộc chat bị xoá.
  run_id          uuid not null,
  -- Webhook đã nhận (2xx).
  notified        boolean not null default false
);

-- Tối đa một alert đang mở mỗi luật, kể cả khi hai lượt xong cùng lúc: lần ghi thứ hai không thêm dòng.
create unique index agent_alerts_one_open_per_rule_idx
  on public.agent_alerts (rule) where resolved_at is null;

create index agent_alerts_fired_at_idx on public.agent_alerts (fired_at desc);

-- ---------- quyền ----------
-- Không policy nào: client không đọc hay ghi được bảng này.
alter table public.agent_alerts enable row level security;

revoke all on public.agent_alerts from anon, authenticated;
