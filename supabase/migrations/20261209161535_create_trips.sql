-- F4 Nhóm đi chơi: một trip có tổng ngân sách, mỗi thành viên tự đặt cap, vào nhóm bằng link mời 7 ngày.
-- Contract: docs/contract/trips.md. api Rust đọc/ghi dưới vai trò `authenticated` của người gọi
-- (db::begin_as), nên RLS và quyền cột dưới đây là lớp chặn cuối, kể cả khi ai đó gọi thẳng
-- PostgREST bằng anon key:
--   - chỉ thành viên đọc được trip và danh sách thành viên (kể cả token mời);
--   - chỉ người tạo đổi tên, tổng ngân sách, link mời;
--   - mỗi người chỉ đổi được cap của chính mình;
--   - vào nhóm chỉ qua private.join_trip (kiểm tra token, hạn, số người).

-- Token mời: 32 byte ngẫu nhiên, base64url không đệm, đúng 43 ký tự (contract mục 3).
create function private.new_invite_token()
returns text
language sql
volatile
set search_path = ''
as $$
  select translate(rtrim(encode(extensions.gen_random_bytes(32), 'base64'), '='), '+/', '-_');
$$;

revoke all on function private.new_invite_token() from public;
grant execute on function private.new_invite_token() to authenticated;

create table public.trips (
  id                uuid primary key default gen_random_uuid(),
  owner_id          uuid not null references public.profiles (id) on delete cascade,
  name              text not null check (char_length(name) between 1 and 80 and name = btrim(name)),
  budget_vnd        bigint not null check (budget_vnd between 0 and 9007199254740991),
  -- Unique cũng là index để tìm theo token. Link mới (4.6): đặt lại hai cột bằng hàm và now().
  invite_token      text not null unique default private.new_invite_token()
    check (invite_token ~ '^[A-Za-z0-9_-]{43}$'),
  invite_expires_at timestamptz not null default now() + interval '7 days',
  created_at        timestamptz not null default now()
);

create index trips_owner_id_idx on public.trips (owner_id);

create table public.trip_members (
  trip_id   uuid not null references public.trips (id) on delete cascade,
  user_id   uuid not null references public.profiles (id) on delete cascade,
  -- null = chưa đặt cap, chỉ bị giới hạn bởi trips.budget_vnd.
  cap_vnd   bigint check (cap_vnd between 0 and 9007199254740991),
  -- clock_timestamp: hai người vào trong cùng một transaction vẫn có thứ tự.
  joined_at timestamptz not null default clock_timestamp(),
  primary key (trip_id, user_id)
);

-- "Các trip của tôi" và mọi policy tra theo user_id.
create index trip_members_user_id_idx on public.trip_members (user_id);

-- ---------- ai là thành viên ----------

-- security definer: policy của trip_members cần đọc chính trip_members, gọi thẳng sẽ đệ quy RLS.
create function private.is_trip_member(p_trip_id uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (
    select 1 from public.trip_members
    where trip_id = p_trip_id and user_id = (select auth.uid())
  );
$$;

revoke all on function private.is_trip_member(uuid) from public;
grant execute on function private.is_trip_member(uuid) to authenticated;

-- ---------- trips ----------

alter table public.trips enable row level security;

create policy "members read their trips" on public.trips
  for select to authenticated
  using ((select private.is_trip_member(id)));
create policy "users create trips they own" on public.trips
  for insert to authenticated
  with check ((select auth.uid()) = owner_id);
create policy "owners update their trips" on public.trips
  for update to authenticated
  using ((select auth.uid()) = owner_id)
  with check ((select auth.uid()) = owner_id);

revoke all on public.trips from anon, authenticated;
grant select on public.trips to authenticated;
-- id do api sinh: insert không dùng RETURNING, vì người tạo chỉ thành thành viên (nên mới đọc
-- được dòng của mình) khi trigger after insert chạy xong.
grant insert (id, owner_id, name, budget_vnd, invite_token, invite_expires_at)
  on public.trips to authenticated;
grant update (name, budget_vnd, invite_token, invite_expires_at) on public.trips to authenticated;

-- Người tạo là thành viên đầu tiên, trong cùng câu insert. security definer vì trip_members
-- không có policy insert: không ai tự thêm mình vào trip của người khác.
create function private.add_trip_owner()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  insert into public.trip_members (trip_id, user_id) values (new.id, new.owner_id);
  return new;
end;
$$;

revoke execute on function private.add_trip_owner() from public;

create trigger trips_add_owner
  after insert on public.trips
  for each row execute function private.add_trip_owner();

-- ---------- trip_members ----------

alter table public.trip_members enable row level security;

create policy "members read the members of their trips" on public.trip_members
  for select to authenticated
  using ((select private.is_trip_member(trip_id)));
-- Contract 4.5: chỉ cap của chính mình, kể cả người tạo không đặt cap thay người khác.
create policy "members set their own cap" on public.trip_members
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

revoke all on public.trip_members from anon, authenticated;
grant select on public.trip_members to authenticated;
grant update (cap_vnd) on public.trip_members to authenticated;

-- ---------- vào nhóm bằng link mời ----------

-- Contract 4.7, bước 6–10. Lỗi có SQLSTATE riêng để api đổi ra đúng problem type:
--   ATP01 invite-not-found · ATP02 invite-expired · ATP03 trip-full · ATP04 profile-not-found.
-- Khoá dòng trip (for update) để hai người vào cùng lúc không vượt 8 thành viên.
create function private.join_trip(p_token text)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_user uuid := (select auth.uid());
  v_trip public.trips%rowtype;
begin
  if v_user is null then
    raise exception 'not signed in' using errcode = '42501';
  end if;
  if not exists (select 1 from public.profiles where id = v_user) then
    raise exception 'no profile' using errcode = 'ATP04';
  end if;

  select * into v_trip from public.trips where invite_token = p_token for update;
  if not found then
    raise exception 'invite not found' using errcode = 'ATP01';
  end if;
  if v_trip.invite_expires_at <= now() then
    raise exception 'invite expired' using errcode = 'ATP02';
  end if;
  if exists (select 1 from public.trip_members where trip_id = v_trip.id and user_id = v_user) then
    return v_trip.id;
  end if;
  if (select count(*) from public.trip_members where trip_id = v_trip.id) >= 8 then
    raise exception 'trip full' using errcode = 'ATP03';
  end if;

  insert into public.trip_members (trip_id, user_id) values (v_trip.id, v_user);
  return v_trip.id;
end;
$$;

revoke all on function private.join_trip(text) from public;
grant execute on function private.join_trip(text) to authenticated;
