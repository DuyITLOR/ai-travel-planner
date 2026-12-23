-- Mọi dòng log JSON mức INFO trở lên của api (docs/contract/agent.md 4.10 "Dòng log được lưu"), giữ 14 ngày, tìm
-- theo một id qua api (docs/contract/admin.md 5.18).
--
-- Ai ghi và đọc: chỉ api (role postgres, chủ bảng nên không bị RLS chặn), sau `require_admin` khi đọc.
-- Mỗi dòng là dòng stdout của api, mỗi giá trị tối đa 2 KiB: chỉ id, tên, thời gian, số đếm và mã, không có tên
-- người dùng, email hay chữ người dùng gõ.

create table public.api_logs (
  id      bigserial primary key,
  "time"  timestamptz not null,
  level   text not null check (char_length(level) between 1 and 10),
  target  text not null check (char_length(target) <= 200),
  message text not null,
  -- Các UUID dòng này nhắc tới: run_id, conversation_id của lượt và mọi UUID trong message hay fields.
  ids     uuid[] not null default '{}',
  -- Cả dòng JSON như stdout (time, level, service, target, message, fields, run_id?, conversation_id?, turn?).
  line    jsonb not null check (jsonb_typeof(line) = 'object')
);

-- Dòng mới nhất trước, và xoá dòng quá 14 ngày.
create index api_logs_time_idx on public.api_logs ("time" desc);
-- Tìm theo một id (`ids @> array[$1]`).
create index api_logs_ids_idx on public.api_logs using gin (ids);

-- ---------- quyền ----------
-- Không policy nào: client không đọc hay ghi được bảng này.
alter table public.api_logs enable row level security;

revoke all on public.api_logs from anon, authenticated;
revoke all on sequence public.api_logs_id_seq from anon, authenticated;
