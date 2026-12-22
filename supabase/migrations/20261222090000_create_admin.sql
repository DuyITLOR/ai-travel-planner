-- F9 Quản trị: cờ admin, trạng thái duyệt bài quảng bá, đơn xin làm doanh nghiệp, trạng thái xử lý báo cáo
-- và cờ ẩn tài khoản khỏi gợi ý bạn đồng hành. Contract: docs/contract/admin.md, docs/contract/posts.md.
--
-- Mọi thao tác admin đi qua api: api kiểm profiles.is_admin rồi ghi bằng vai trò của chính nó, nên không cột
-- nào dưới đây được cấp quyền update cho anon/authenticated. Người dùng thường không tự duyệt, không tự
-- thành admin, không tự thành doanh nghiệp và không tự gỡ cờ ẩn của mình được.
--
-- Cột chỉ admin cần (ai là admin, ghi chú và người duyệt) cũng không đọc được qua PostgREST: quyền select
-- của profiles, posts và user_reports chuyển sang theo cột ở cuối file.

-- ---------- profiles.is_admin ----------
-- Chỉ đặt bằng SQL: update public.profiles set is_admin = true where id = '<uuid>';
-- Quyền update của profiles là theo cột (display_name, bio, avatar_path), nên cột mới không ai ghi được.
alter table public.profiles
  add column is_admin boolean not null default false,
  -- Ẩn khỏi gợi ý bạn đồng hành (admin.md 5.9). Nằm ở profiles, không ở travel_profiles: mọi tài khoản đều
  -- có dòng profiles, nên cờ vẫn giữ khi người bị báo tạo hồ sơ du lịch sau này.
  add column hidden_from_companions boolean not null default false;

-- isAdmin của GET /me (posts.md mục 3) khi api chạy dưới quyền người gọi, vì cột is_admin không đọc được.
create function private.is_admin()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce(
    (select p.is_admin from public.profiles p where p.id = (select auth.uid())),
    false
  );
$$;

revoke all on function private.is_admin() from public;
grant execute on function private.is_admin() to authenticated;

-- ---------- posts: trạng thái duyệt ----------
-- Bài đã có giữ 'approved' (giá trị mặc định khi thêm cột), kể cả bài quảng bá: chúng đã hiện từ trước.
alter table public.posts
  add column status      text not null default 'approved'
    check (status in ('pending', 'approved', 'rejected')),
  add column reviewed_by uuid references public.profiles (id) on delete set null,
  add column reviewed_at timestamptz,
  add column review_note text
    check (review_note is null or char_length(review_note) between 1 and 500);

-- Bài mới: quảng bá chờ duyệt, khoảnh khắc hiện ngay. Quyền insert theo cột không có status hay reviewed_*,
-- nên client gọi thẳng PostgREST không gửi được chúng; trigger vẫn đặt lại cho chắc.
create function private.set_new_post_status()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.status := case when new.kind = 'promo' then 'pending' else 'approved' end;
  new.reviewed_by := null;
  new.reviewed_at := null;
  new.review_note := null;
  return new;
end;
$$;

revoke execute on function private.set_new_post_status() from public;

create trigger posts_set_new_status
  before insert on public.posts
  for each row execute function private.set_new_post_status();

-- reviewNote của Post (posts.md mục 3): chỉ tác giả của bài bị từ chối đọc được, vì cột review_note không
-- đọc được. Khách cũng gọi (bảng tin), nên anon cần quyền vào schema private; mọi hàm khác trong đó đã
-- thu hồi quyền của public.
create function private.own_review_note(p_post uuid)
returns text
language sql
stable
security definer
set search_path = ''
as $$
  select p.review_note from public.posts p
  where p.id = p_post and p.status = 'rejected' and p.author_id = (select auth.uid());
$$;

revoke all on function private.own_review_note(uuid) from public;
grant usage on schema private to anon;
grant execute on function private.own_review_note(uuid) to anon, authenticated;

-- Hàng chờ duyệt của admin (admin.md 5.2) và bảng tin chỉ đọc bài 'approved'.
create index posts_pending_created_at_idx
  on public.posts (created_at desc)
  where status = 'pending';

-- Bài chưa duyệt hay bị từ chối chỉ tác giả thấy (posts.md 4.10).
drop policy "posts are public" on public.posts;
create policy "approved posts are public, authors see their own" on public.posts
  for select to anon, authenticated
  using (status = 'approved' or (select auth.uid()) = author_id);

-- Like và bình luận chỉ trên bài người gọi thấy được. Câu con chạy dưới RLS của posts ở trên.
drop policy "likes are public" on public.post_likes;
create policy "likes of visible posts are public" on public.post_likes
  for select to anon, authenticated
  using (exists (select 1 from public.posts p where p.id = post_id));
drop policy "users like as themselves" on public.post_likes;
create policy "users like visible posts as themselves" on public.post_likes
  for insert to authenticated
  with check (
    (select auth.uid()) = user_id
    and exists (select 1 from public.posts p where p.id = post_id)
  );

drop policy "comments are public" on public.post_comments;
create policy "comments of visible posts are public" on public.post_comments
  for select to anon, authenticated
  using (exists (select 1 from public.posts p where p.id = post_id));
drop policy "users comment as themselves" on public.post_comments;
create policy "users comment on visible posts as themselves" on public.post_comments
  for insert to authenticated
  with check (
    (select auth.uid()) = author_id
    and exists (select 1 from public.posts p where p.id = post_id)
  );

-- ---------- business_applications ----------
create table public.business_applications (
  id            uuid primary key default gen_random_uuid(),
  user_id       uuid not null references public.profiles (id) on delete cascade,
  business_name text not null check (char_length(btrim(business_name)) between 1 and 80),
  -- Số điện thoại, email hay trang web. Chỉ người nộp và admin đọc; không vào log hay prompt.
  contact       text not null check (char_length(btrim(contact)) between 1 and 120),
  detail        text check (detail is null or char_length(detail) between 1 and 500),
  place_id      text references public.places (id) on delete set null,
  status        text not null default 'pending'
    check (status in ('pending', 'approved', 'rejected')),
  review_note   text check (review_note is null or char_length(review_note) between 1 and 500),
  reviewed_by   uuid references public.profiles (id) on delete set null,
  reviewed_at   timestamptz,
  created_at    timestamptz not null default now()
);

-- Mỗi người một đơn đang chờ (admin.md 4.2: 409 application-pending).
create unique index business_applications_one_pending_idx
  on public.business_applications (user_id)
  where status = 'pending';
create index business_applications_user_id_created_at_idx
  on public.business_applications (user_id, created_at desc);
create index business_applications_status_created_at_idx
  on public.business_applications (status, created_at);

alter table public.business_applications enable row level security;

create policy "users read their own business applications" on public.business_applications
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users file their own business applications" on public.business_applications
  for insert to authenticated
  with check (
    (select auth.uid()) = user_id
    and not (select private.is_verified_business())
  );

-- Không có policy update hay delete: chỉ api (admin) đổi trạng thái. status, review_* và created_at luôn lấy
-- giá trị mặc định khi người dùng nộp.
revoke all on public.business_applications from anon, authenticated;
grant select on public.business_applications to authenticated;
grant insert (user_id, business_name, contact, detail, place_id)
  on public.business_applications to authenticated;

-- ---------- user_reports: trạng thái xử lý ----------
-- Khoá vẫn là (reporter_id, reported_id); id để admin gọi tên một báo cáo trên đường dẫn (admin.md 5.9).
alter table public.user_reports
  add column id              uuid not null default gen_random_uuid() unique,
  add column status          text not null default 'open'
    check (status in ('open', 'resolved', 'dismissed')),
  add column resolution_note text
    check (resolution_note is null or char_length(resolution_note) between 1 and 500),
  add column resolved_by     uuid references public.profiles (id) on delete set null,
  add column resolved_at     timestamptz;

create index user_reports_status_updated_at_idx
  on public.user_reports (status, updated_at desc);
create index user_reports_reported_id_idx
  on public.user_reports (reported_id);

-- updated_at là lần người báo báo cáo (companions.md 3.5, admin.md 5.0): admin xử lý thì không đổi nó.
drop trigger user_reports_touch_updated_at on public.user_reports;
create trigger user_reports_touch_updated_at
  before update of reason, detail on public.user_reports
  for each row execute function private.touch_updated_at();

-- Báo cáo lại một báo cáo đã xử lý đưa nó về chờ admin xem lại (admin.md 5.0).
create function private.reopen_user_report()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.status := 'open';
  new.resolution_note := null;
  new.resolved_by := null;
  new.resolved_at := null;
  return new;
end;
$$;

revoke execute on function private.reopen_user_report() from public;

create trigger user_reports_reopen
  before update of reason, detail on public.user_reports
  for each row execute function private.reopen_user_report();

-- ---------- gợi ý bạn đồng hành bỏ tài khoản bị ẩn ----------
-- Như bản ở *_create_companions.sql, thêm `not p.hidden_from_companions`: kể cả khi người đó tự bật lại
-- is_public. Người bị ẩn vẫn xem được gợi ý của mình.
create or replace function private.companion_candidates()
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
    and not p.hidden_from_companions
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

-- ---------- quyền đọc theo cột ----------
-- Supabase cấp select cả bảng, nên ai có anon key cũng đọc được mọi cột qua PostgREST. Cấp lại đúng các cột
-- người dùng được thấy; cột thêm sau này mặc định không đọc được. api đọc các cột bị bỏ bằng vai trò của nó
-- (admin) hoặc qua private.is_admin() và private.own_review_note().
revoke select on public.profiles from anon, authenticated;
grant select (id, display_name, bio, avatar_path, is_verified_business, created_at)
  on public.profiles to anon, authenticated;

revoke select on public.posts from anon, authenticated;
grant select (id, author_id, kind, body, place_id, image_path, image_paths, status, reviewed_at, created_at)
  on public.posts to anon, authenticated;

-- Người báo thấy báo cáo của mình đã được xử lý chưa, nhưng không thấy ghi chú hay ai xử lý.
revoke select on public.user_reports from anon, authenticated;
grant select (id, reporter_id, reported_id, reason, detail, status, created_at, updated_at)
  on public.user_reports to authenticated;
