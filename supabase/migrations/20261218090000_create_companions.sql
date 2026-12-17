-- F8 Tìm bạn đồng hành: hồ sơ công khai, chặn và báo cáo.
-- Contract: docs/contract/companions.md. api Rust đọc/ghi dưới vai trò `authenticated` của người gọi
-- (db::begin_as), nên RLS và quyền cột dưới đây là lớp chặn cuối.
--
-- Chỉ thêm, không sửa gì đã có: travel_profiles vẫn chỉ đọc được dòng của chính mình. Hồ sơ du lịch của
-- người khác chỉ đọc qua private.companion_candidates(), hàm tự kiểm người gọi đã công khai và lọc chặn.

-- ---------- travel_profiles.is_public ----------
-- Mặc định không công khai (contract mục 1).
alter table public.travel_profiles
  add column is_public boolean not null default false;

grant update (is_public) on public.travel_profiles to authenticated;

-- updated_at là lần lưu hồ sơ du lịch cuối (travel-profile contract mục 3): bật tắt is_public không phải
-- lưu hồ sơ. Trigger chỉ chạy khi câu update ghi một cột của hồ sơ, kể cả với cùng giá trị (lưu lại cùng body
-- vẫn cho updatedAt mới hơn, travel-profile contract mục 4.2); `set is_public` một mình không chạy nó.
drop trigger travel_profiles_touch_updated_at on public.travel_profiles;
create trigger travel_profiles_touch_updated_at
  before update of interests, pace, daily_budget, free_times on public.travel_profiles
  for each row execute function private.touch_updated_at();

-- Người công khai, mới cập nhật trước: thứ tự companion_candidates() đọc.
create index travel_profiles_public_updated_at_idx
  on public.travel_profiles (updated_at desc)
  where is_public;

-- ---------- user_blocks ----------
create table public.user_blocks (
  blocker_id uuid not null references public.profiles (id) on delete cascade,
  blocked_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (blocker_id, blocked_id),
  constraint user_blocks_not_self check (blocker_id <> blocked_id)
);

-- "Ai đã chặn tôi", để lọc theo cả hai chiều.
create index user_blocks_blocked_id_idx on public.user_blocks (blocked_id);

alter table public.user_blocks enable row level security;

-- Mỗi người chỉ thấy người mình chặn, không thấy ai chặn mình.
create policy "users read their own blocks" on public.user_blocks
  for select to authenticated
  using ((select auth.uid()) = blocker_id);
create policy "users add their own blocks" on public.user_blocks
  for insert to authenticated
  with check ((select auth.uid()) = blocker_id);
create policy "users remove their own blocks" on public.user_blocks
  for delete to authenticated
  using ((select auth.uid()) = blocker_id);

revoke all on public.user_blocks from anon, authenticated;
grant select, delete on public.user_blocks to authenticated;
grant insert (blocker_id, blocked_id) on public.user_blocks to authenticated;

-- ---------- user_reports ----------
-- Một dòng cho mỗi cặp: báo cáo lại thì cập nhật. Xử lý báo cáo là việc của admin (F9).
create table public.user_reports (
  reporter_id uuid not null references public.profiles (id) on delete cascade,
  reported_id uuid not null references public.profiles (id) on delete cascade,
  reason      text not null
    check (reason in ('spam', 'harassment', 'fake_profile', 'inappropriate', 'other')),
  detail      text check (detail is null or char_length(detail) between 1 and 500),
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now(),
  primary key (reporter_id, reported_id),
  constraint user_reports_not_self check (reporter_id <> reported_id)
);

alter table public.user_reports enable row level security;

create policy "users read their own reports" on public.user_reports
  for select to authenticated
  using ((select auth.uid()) = reporter_id);
create policy "users file their own reports" on public.user_reports
  for insert to authenticated
  with check ((select auth.uid()) = reporter_id);
create policy "users update their own reports" on public.user_reports
  for update to authenticated
  using ((select auth.uid()) = reporter_id)
  with check ((select auth.uid()) = reporter_id);

-- Không có policy hay quyền delete: báo cáo không rút lại được.
revoke all on public.user_reports from anon, authenticated;
grant select on public.user_reports to authenticated;
grant insert (reporter_id, reported_id, reason, detail) on public.user_reports to authenticated;
grant update (reason, detail) on public.user_reports to authenticated;

-- updated_at do database đặt (hàm có sẵn từ *_create_travel_profiles.sql).
create trigger user_reports_touch_updated_at
  before update on public.user_reports
  for each row execute function private.touch_updated_at();

-- ---------- private.companion_candidates() ----------
-- Ứng viên gợi ý của người gọi (contract mục 4.2). security definer vì travel_profiles chỉ cho đọc dòng
-- của mình, và user_blocks không cho thấy ai chặn mình. Vì vậy hàm:
--   * không trả gì khi người gọi chưa công khai (hay là anon: auth.uid() null);
--   * chỉ trả người công khai, khác người gọi, không có lượt chặn nào giữa hai người;
--   * chỉ trả đúng các cột gợi ý cần, tối đa 100 dòng.
-- Schema private không mở qua PostgREST: chỉ api gọi được hàm này.
create function private.companion_candidates()
returns table (
  candidate_id uuid,
  display_name text,
  bio          text,
  avatar_path  text,
  interests    text[],
  pace         text,
  daily_budget text,
  free_times   text[]
)
language sql
stable
security definer
set search_path = ''
as $$
  select p.id, p.display_name, p.bio, p.avatar_path,
         t.interests, t.pace, t.daily_budget, t.free_times
  from public.travel_profiles t
  join public.profiles p on p.id = t.user_id
  where t.is_public
    and t.user_id <> (select auth.uid())
    and exists (
      select 1 from public.travel_profiles me
      where me.user_id = (select auth.uid()) and me.is_public
    )
    and not exists (
      select 1 from public.user_blocks b
      where (b.blocker_id = (select auth.uid()) and b.blocked_id = t.user_id)
         or (b.blocker_id = t.user_id and b.blocked_id = (select auth.uid()))
    )
  order by t.updated_at desc, t.user_id
  limit 100;
$$;

revoke all on function private.companion_candidates() from public;
grant execute on function private.companion_candidates() to authenticated;
