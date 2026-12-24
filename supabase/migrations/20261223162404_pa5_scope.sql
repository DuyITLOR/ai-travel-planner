-- PA#5: sửa lịch cùng nhau, báo điểm từ một lịch, phiên lập lịch.
-- docs/contract/itineraries.md 3.1, 4.5, 4.8; docs/contract/admin.md 4.3, 5.11, 5.17.
-- Chỉ thêm (cột có mặc định, policy, bảng mới): không xoá gì của dữ liệu đang có.

-- ---------- itineraries: version, người sửa gần nhất, thành viên sửa được ----------

alter table public.itineraries
  add column version integer not null default 1 check (version >= 1),
  add column updated_by uuid references public.profiles (id) on delete set null;

-- Không cấp quyền ghi cột version, updated_by: trigger dưới đây đặt chúng, client không gửi được.
-- Trigger còn chặn thành viên (không phải người đã lưu) đổi nhóm, người lưu hay cuộc chat của lịch.
create function private.itineraries_track_editor()
  returns trigger
  language plpgsql
  set search_path = ''
as $$
begin
  -- Độ sâu > 1: lệnh do khoá ngoại sinh ra (xoá nhóm, xoá người dùng), không phải một lần lưu.
  if pg_trigger_depth() > 1 then
    return new;
  end if;
  if tg_op = 'INSERT' then
    new.version := 1;
    new.updated_by := auth.uid();
    return new;
  end if;
  if auth.uid() is distinct from old.user_id
     and (new.trip_id is distinct from old.trip_id
          or new.conversation_id is distinct from old.conversation_id
          or new.user_id is distinct from old.user_id) then
    raise exception 'only the one who saved an itinerary moves it or changes its conversation'
      using errcode = '42501';
  end if;
  new.version := old.version + 1;
  new.updated_by := auth.uid();
  return new;
end;
$$;

create trigger itineraries_track_editor
  before insert or update on public.itineraries
  for each row execute function private.itineraries_track_editor();

-- Thành viên của nhóm sửa lịch của nhóm (4.5). Policy update cộng dồn (OR) với
-- "users update their own itineraries"; xoá vẫn chỉ người đã lưu.
create policy "members update the itineraries of their trips" on public.itineraries
  for update to authenticated
  using (trip_id is not null and private.is_trip_member(trip_id))
  with check (trip_id is not null and private.is_trip_member(trip_id));

-- api thay cả danh sách điểm dừng (xoá rồi chèn lại) khi một thành viên lưu.
create policy "members add stops to their trips' itineraries" on public.itinerary_stops
  for insert to authenticated
  with check (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.trip_id is not null and private.is_trip_member(i.trip_id)
  ));

create policy "members remove stops from their trips' itineraries" on public.itinerary_stops
  for delete to authenticated
  using (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.trip_id is not null and private.is_trip_member(i.trip_id)
  ));

-- ---------- place_reports: báo từ một lịch, hai lý do mới ----------

alter table public.place_reports
  add column itinerary_id uuid references public.itineraries (id) on delete set null,
  add column conversation_id uuid references public.agent_conversations (id) on delete set null;

alter table public.place_reports drop constraint place_reports_reason_check;
alter table public.place_reports add constraint place_reports_reason_check check (reason in (
  'closed', 'wrong_address', 'wrong_description', 'wrong_price', 'wrong_hours', 'wrong_route',
  'too_far', 'not_a_good_fit', 'other'));

-- 5.11 `?conversationId=`: báo cáo của một cuộc chat.
create index place_reports_conversation_id_idx
  on public.place_reports (conversation_id, updated_at desc) where conversation_id is not null;

-- ---------- plan_sessions: từ lúc mở yêu cầu tới lúc lưu (itineraries.md 4.8, admin.md 5.17) ----------

create table public.plan_sessions (
  id                       uuid primary key default gen_random_uuid(),
  user_id                  uuid not null references public.profiles (id) on delete cascade,
  mode                     text check (mode in ('agent', 'manual')),
  opened_at                timestamptz not null default now(),
  saved_at                 timestamptz,
  itinerary_id             uuid references public.itineraries (id) on delete set null,
  conversation_id          uuid references public.agent_conversations (id) on delete set null,
  edits                    integer check (edits between 0 and 10000),
  checks_with_violations   integer not null default 0 check (checks_with_violations >= 0),
  violations_seen          integer not null default 0 check (violations_seen >= 0),
  rejected_saves           integer not null default 0 check (rejected_saves >= 0),
  violations_blocked       integer not null default 0 check (violations_blocked >= 0),
  agent_violations_blocked integer not null default 0 check (agent_violations_blocked >= 0),
  elapsed_ms               bigint check (elapsed_ms >= 0),
  constraint plan_sessions_saved_together check (
    (saved_at is null) = (elapsed_ms is null) and (saved_at is null) = (edits is null))
);

create index plan_sessions_opened_at_idx on public.plan_sessions (opened_at desc);
create index plan_sessions_user_id_idx on public.plan_sessions (user_id);

-- Không policy, không quyền: api ghi bằng vai trò của nó, người mở phiên luôn là người gọi, chỉ admin
-- đọc (qua api).
alter table public.plan_sessions enable row level security;
revoke all on public.plan_sessions from anon, authenticated;
