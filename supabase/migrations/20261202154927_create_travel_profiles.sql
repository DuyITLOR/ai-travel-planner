-- F1 Hồ sơ du lịch: sở thích, nhịp đi, mức chi một ngày, thời gian thường rảnh của một người.
-- Contract: docs/contract/travel-profile.md. api Rust đọc/ghi dưới vai trò `authenticated` của
-- người gọi, nên RLS và quyền cột dưới đây là lớp chặn cuối.
-- Hồ sơ là riêng tư: không có policy nào cho `anon`, và mỗi người chỉ thấy dòng của mình.

create table public.travel_profiles (
  user_id      uuid primary key references public.profiles (id) on delete cascade,
  -- Bộ tag của places.interests (data/README.md). Bản sao trong Rust:
  -- apps/api/src/travel_profile/model.rs (INTERESTS); một unit test so hai danh sách.
  interests    text[] not null default '{}'
    check (interests <@ array[
      'history', 'culture', 'art', 'architecture', 'religion', 'nature', 'photography',
      'food', 'street_food', 'cafe', 'nightlife', 'shopping', 'entertainment',
      'local_life', 'family', 'music', 'view'
    ]::text[]),
  pace         text check (pace in ('relaxed', 'moderate', 'packed')),
  -- Mã khoảng chi, không phải số tiền: không dùng để tính chi phí.
  daily_budget text check (daily_budget in ('under_300k', '300k_500k', '500k_1m', 'over_1m')),
  free_times   text[] not null default '{}'
    check (free_times <@ array['weekday_evening', 'saturday', 'sunday']::text[]),
  updated_at   timestamptz not null default now(),
  -- api gộp phần tử trùng trước khi lưu; chặn mảng phình to khi ai đó gọi thẳng PostgREST.
  constraint travel_profiles_interests_size check (cardinality(interests) <= 17),
  constraint travel_profiles_free_times_size check (cardinality(free_times) <= 3)
);

alter table public.travel_profiles enable row level security;

create policy "users read their own travel profile" on public.travel_profiles
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users create their own travel profile" on public.travel_profiles
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users update their own travel profile" on public.travel_profiles
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

-- Supabase mặc định cấp mọi quyền trên bảng public cho anon/authenticated: thu hồi hết rồi
-- cấp lại đúng những cột người dùng được nhập. updated_at luôn do database đặt.
revoke all on public.travel_profiles from anon, authenticated;
grant select on public.travel_profiles to authenticated;
grant insert (user_id, interests, pace, daily_budget, free_times)
  on public.travel_profiles to authenticated;
grant update (interests, pace, daily_budget, free_times)
  on public.travel_profiles to authenticated;

create function private.touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

revoke execute on function private.touch_updated_at() from public;

create trigger travel_profiles_touch_updated_at
  before update on public.travel_profiles
  for each row execute function private.touch_updated_at();
