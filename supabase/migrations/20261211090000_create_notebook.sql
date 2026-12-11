-- F3 Sổ địa điểm: nơi muốn đi (đã lưu), nơi đã đi (check-in) và review 1–5 sao.
-- Contract: docs/contract/notebook.md. api Rust đọc/ghi dưới vai trò của người gọi (db::begin_as),
-- nên RLS dưới đây là lớp chặn cuối.
--
-- Nơi đã lưu và nơi đã đi là riêng tư: chỉ chủ đọc. Review công khai, như bài đăng.
-- Mỗi người một dòng cho mỗi địa điểm ở cả ba bảng (khoá chính (user_id, place_id)).

-- ---------- saved_places ----------
create table public.saved_places (
  user_id  uuid not null references public.profiles (id) on delete cascade,
  place_id text not null references public.places (id) on delete cascade,
  saved_at timestamptz not null default now(),
  primary key (user_id, place_id)
);

-- Sổ của một người, mới lưu trước.
create index saved_places_user_id_saved_at_idx
  on public.saved_places (user_id, saved_at desc);

-- ---------- place_visits ----------
create table public.place_visits (
  user_id    uuid not null references public.profiles (id) on delete cascade,
  place_id   text not null references public.places (id) on delete cascade,
  -- Lần check-in đầu; check-in lại chỉ đổi ghi chú.
  visited_at timestamptz not null default now(),
  note       text check (char_length(note) between 1 and 200),
  primary key (user_id, place_id)
);

create index place_visits_user_id_visited_at_idx
  on public.place_visits (user_id, visited_at desc);

-- ---------- place_reviews ----------
create table public.place_reviews (
  user_id    uuid not null,
  place_id   text not null,
  rating     smallint not null check (rating between 1 and 5),
  body       text check (char_length(body) between 1 and 500),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  primary key (user_id, place_id),
  -- Chỉ review được nơi đã check-in; không còn check-in thì review đi theo.
  foreign key (user_id, place_id)
    references public.place_visits (user_id, place_id) on delete cascade
);

-- Review của một địa điểm, mới viết trước.
create index place_reviews_place_id_updated_at_idx
  on public.place_reviews (place_id, updated_at desc);

-- ---------- RLS ----------
alter table public.saved_places enable row level security;
alter table public.place_visits enable row level security;
alter table public.place_reviews enable row level security;

create policy "users read their own saved places" on public.saved_places
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users add their own saved places" on public.saved_places
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users remove their own saved places" on public.saved_places
  for delete to authenticated
  using ((select auth.uid()) = user_id);

create policy "users read their own visits" on public.place_visits
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users add their own visits" on public.place_visits
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users update their own visits" on public.place_visits
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

create policy "reviews are public" on public.place_reviews
  for select to anon, authenticated using (true);
create policy "users write their own reviews" on public.place_reviews
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users update their own reviews" on public.place_reviews
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

-- updated_at do database đặt (hàm có sẵn từ *_create_travel_profiles.sql).
create trigger place_reviews_touch_updated_at
  before update on public.place_reviews
  for each row execute function private.touch_updated_at();

-- ---------- Quyền ----------
-- Như *_create_itineraries.sql: bỏ quyền mặc định của Supabase rồi chỉ cấp đúng cột api ghi,
-- để người dùng gọi thẳng PostgREST không sửa được saved_at, visited_at hay created_at.
revoke all on public.saved_places from anon, authenticated;
revoke all on public.place_visits from anon, authenticated;
revoke all on public.place_reviews from anon, authenticated;

grant select, delete on public.saved_places to authenticated;
grant insert (user_id, place_id) on public.saved_places to authenticated;

grant select on public.place_visits to authenticated;
grant insert (user_id, place_id, note) on public.place_visits to authenticated;
grant update (note) on public.place_visits to authenticated;

grant select on public.place_reviews to anon, authenticated;
grant insert (user_id, place_id, rating, body) on public.place_reviews to authenticated;
grant update (rating, body) on public.place_reviews to authenticated;
