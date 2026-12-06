-- Quyền của F1 Hồ sơ du lịch (RLS + quyền cột + trigger updated_at). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(17);

-- Người dùng thử A và B. Trigger của bảng posts tạo profile khi thêm vào auth.users.
insert into auth.users (id, email, aud, role, raw_user_meta_data) values
  ('a0000000-0000-4000-8000-000000000001', 'a@test.local', 'authenticated', 'authenticated', '{}'),
  ('b0000000-0000-4000-8000-000000000002', 'b@test.local', 'authenticated', 'authenticated', '{}');

-- B đã có hồ sơ từ trước, lưu từ năm 2000: để thấy update đổi updated_at
-- (now() đứng yên trong một transaction nên không so được hai lần lưu liên tiếp).
insert into public.travel_profiles (user_id, interests, pace, updated_at) values
  ('b0000000-0000-4000-8000-000000000002', '{cafe}', 'relaxed', '2000-01-01T00:00:00Z');

-- ---------- Đăng nhập là A ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select is(
  (select count(*)::int from public.travel_profiles),
  0,
  'A không thấy hồ sơ của B'
);

-- Đúng câu lệnh của apps/api/src/travel_profile/pg.rs, nhánh insert.
select results_eq(
  $$insert into public.travel_profiles (user_id, interests, pace, daily_budget, free_times)
    values ('a0000000-0000-4000-8000-000000000001'::uuid, '{culture,cafe}', 'moderate',
            '300k_500k', '{saturday}')
    on conflict (user_id) do update
      set interests = excluded.interests, pace = excluded.pace,
          daily_budget = excluded.daily_budget, free_times = excluded.free_times
    returning interests, pace, daily_budget, free_times$$,
  $$values ('{culture,cafe}'::text[], 'moderate', '300k_500k', '{saturday}'::text[])$$,
  'A lưu hồ sơ lần đầu bằng câu upsert của api'
);
-- Cùng câu lệnh, nhánh conflict: thay cả bốn trường.
select results_eq(
  $$insert into public.travel_profiles (user_id, interests, pace, daily_budget, free_times)
    values ('a0000000-0000-4000-8000-000000000001'::uuid, '{nature}', null, null, '{}')
    on conflict (user_id) do update
      set interests = excluded.interests, pace = excluded.pace,
          daily_budget = excluded.daily_budget, free_times = excluded.free_times
    returning interests, pace, daily_budget, free_times$$,
  $$values ('{nature}'::text[], null::text, null::text, '{}'::text[])$$,
  'A lưu lần hai: câu upsert thay toàn bộ hồ sơ'
);
select is(
  (select count(*)::int from public.travel_profiles),
  1,
  'A đọc được đúng một dòng: của mình'
);

select throws_ok(
  $$insert into public.travel_profiles (user_id, interests)
    values ('b0000000-0000-4000-8000-000000000002', '{food}')
    on conflict (user_id) do update set interests = excluded.interests$$,
  '42501', null,
  'A không ghi đè được hồ sơ của B bằng upsert'
);
select results_eq(
  $$with u as (update public.travel_profiles set pace = 'packed'
               where user_id = 'b0000000-0000-4000-8000-000000000002' returning 1)
    select count(*)::int from u$$,
  $$values (0)$$,
  'A không sửa được hồ sơ của B bằng update'
);
select throws_ok(
  $$update public.travel_profiles set interests = '{surfing}'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'tag sở thích lạ bị từ chối'
);
select throws_ok(
  $$update public.travel_profiles set pace = 'sprint'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'mã nhịp đi lạ bị từ chối'
);
select throws_ok(
  $$update public.travel_profiles set daily_budget = '300000'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'mức chi phải là mã khoảng, không phải số tiền'
);
select throws_ok(
  $$update public.travel_profiles set free_times = '{monday}'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'mã thời gian rảnh lạ bị từ chối'
);
select throws_ok(
  $$update public.travel_profiles set updated_at = '9999-01-01'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự đặt updated_at khi update'
);
select throws_ok(
  $$update public.travel_profiles set user_id = 'b0000000-0000-4000-8000-000000000002'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không chuyển hồ sơ của mình sang tài khoản khác'
);
select throws_ok(
  $$delete from public.travel_profiles
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'không ai xoá hồ sơ qua API'
);

-- ---------- Đăng nhập là B ----------
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);

select throws_ok(
  $$insert into public.travel_profiles (user_id, updated_at)
    values ('b0000000-0000-4000-8000-000000000002', '9999-01-01')
    on conflict (user_id) do nothing$$,
  '42501', null,
  'B không tự đặt updated_at khi insert'
);
select results_eq(
  $$insert into public.travel_profiles (user_id, interests, pace, daily_budget, free_times)
    values ('b0000000-0000-4000-8000-000000000002'::uuid, '{cafe}', 'relaxed', null, '{}')
    on conflict (user_id) do update
      set interests = excluded.interests, pace = excluded.pace,
          daily_budget = excluded.daily_budget, free_times = excluded.free_times
    returning updated_at = now()$$,
  $$values (true)$$,
  'lưu lại hồ sơ cũ: trigger đặt updated_at về thời điểm lưu'
);

-- ---------- Khách chưa đăng nhập ----------
reset role;
set local role anon;
select set_config('request.jwt.claims', '{"role": "anon"}', true);

select throws_ok(
  $$select 1 from public.travel_profiles$$,
  '42501', null,
  'Khách không đọc được hồ sơ du lịch'
);
select throws_ok(
  $$insert into public.travel_profiles (user_id)
    values ('a0000000-0000-4000-8000-000000000001')$$,
  '42501', null,
  'Khách không ghi được hồ sơ du lịch'
);

select * from finish();
rollback;
