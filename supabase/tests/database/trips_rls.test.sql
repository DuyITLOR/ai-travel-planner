-- Quyền của F4 Nhóm đi chơi (docs/contract/trips.md). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(24);

-- A tạo trip, B vào bằng link, C là người ngoài, D..J để làm đầy trip thứ hai.
insert into auth.users (id, email, aud, role, raw_user_meta_data)
select ('a0000000-0000-4000-8000-0000000000' || lpad(n::text, 2, '0'))::uuid,
       'u' || n || '@test.local', 'authenticated', 'authenticated', '{}'
from generate_series(1, 10) as n;

-- ---------- A tạo trip ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select lives_ok(
  $$insert into public.trips (id, owner_id, name, budget_vnd, invite_token, invite_expires_at)
    values ('70000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001',
            'Cuối tuần', 4000000, repeat('a', 43), now() + interval '7 days')$$,
  'A tạo trip của chính mình'
);
select throws_ok(
  $$insert into public.trips (id, owner_id, name, budget_vnd, invite_token, invite_expires_at)
    values (gen_random_uuid(), 'a0000000-0000-4000-8000-000000000002',
            'Giả', 1, repeat('b', 43), now() + interval '7 days')$$,
  '42501', null,
  'A không tạo được trip đứng tên người khác'
);
select lives_ok(
  $$insert into public.trips (id, owner_id, name, budget_vnd)
    values ('70000000-0000-4000-8000-000000000003', 'a0000000-0000-4000-8000-000000000001',
            'Mặc định', 1)$$,
  'không gửi token: database tự sinh'
);
select ok(
  (select invite_token ~ '^[A-Za-z0-9_-]{43}$'
          and invite_expires_at between now() + interval '7 days' - interval '1 minute'
                                    and now() + interval '7 days'
   from public.trips where id = '70000000-0000-4000-8000-000000000003'),
  'token mặc định 43 ký tự base64url, hạn 7 ngày'
);
select is(
  (select count(*)::int from public.trip_members
   where trip_id = '70000000-0000-4000-8000-000000000001'),
  1,
  'người tạo là thành viên đầu tiên (trigger)'
);
select throws_ok(
  $$insert into public.trip_members (trip_id, user_id)
    values ('70000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000003')$$,
  '42501', null,
  'không ai tự thêm người vào trip: chỉ qua join_trip'
);

-- ---------- C chưa vào: không thấy gì ----------
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);
select is((select count(*)::int from public.trips), 0, 'người ngoài không thấy trip');
select is((select count(*)::int from public.trip_members), 0, 'người ngoài không thấy thành viên');

-- ---------- B vào bằng link ----------
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);
select throws_ok(
  $$select private.join_trip('sai-token')$$, 'ATP01', null, 'token sai: ATP01 invite-not-found'
);
select is(
  private.join_trip(repeat('a', 43)),
  '70000000-0000-4000-8000-000000000001'::uuid,
  'B vào trip bằng token'
);
select is(
  private.join_trip(repeat('a', 43)),
  '70000000-0000-4000-8000-000000000001'::uuid,
  'vào lại: không đổi gì'
);
select is(
  (select count(*)::int from public.trip_members), 2, 'B thấy hai thành viên, không bị thêm lần hai'
);
select is((select budget_vnd from public.trips), 4000000::bigint, 'B đọc được tổng ngân sách');

-- ---------- cap: chỉ của chính mình ----------
update public.trip_members set cap_vnd = 800000
  where user_id = 'a0000000-0000-4000-8000-000000000002';
update public.trip_members set cap_vnd = 1
  where user_id = 'a0000000-0000-4000-8000-000000000001';
select is(
  (select cap_vnd from public.trip_members where user_id = 'a0000000-0000-4000-8000-000000000002'),
  800000::bigint,
  'B đặt cap của chính mình'
);
select is(
  (select cap_vnd from public.trip_members where user_id = 'a0000000-0000-4000-8000-000000000001'),
  null::bigint,
  'B không đổi được cap của A'
);
select throws_ok(
  $$update public.trip_members set joined_at = now()
    where user_id = 'a0000000-0000-4000-8000-000000000002'$$,
  '42501', null,
  'thành viên chỉ ghi được cột cap_vnd'
);

-- ---------- tổng ngân sách: chỉ người tạo ----------
update public.trips set budget_vnd = 1;
select is((select budget_vnd from public.trips), 4000000::bigint, 'B không đổi được tổng ngân sách');

select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
update public.trips set budget_vnd = 5000000 where id = '70000000-0000-4000-8000-000000000001';
select is(
  (select budget_vnd from public.trips where id = '70000000-0000-4000-8000-000000000001'),
  5000000::bigint,
  'A (người tạo) đổi tổng ngân sách'
);
update public.trip_members set cap_vnd = 1
  where user_id = 'a0000000-0000-4000-8000-000000000002';
select is(
  (select cap_vnd from public.trip_members where user_id = 'a0000000-0000-4000-8000-000000000002'),
  800000::bigint,
  'người tạo cũng không đổi được cap của B'
);

-- ---------- link hết hạn ----------
update public.trips set invite_token = repeat('c', 43), invite_expires_at = now() - interval '1 second'
  where id = '70000000-0000-4000-8000-000000000001';
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);
select throws_ok(
  $$select private.join_trip(repeat('a', 43))$$, 'ATP01', null, 'token cũ hết dùng sau khi đổi link'
);
select throws_ok(
  $$select private.join_trip(repeat('c', 43))$$, 'ATP02', null, 'link quá hạn: ATP02 invite-expired'
);

-- ---------- trip đủ 8 người ----------
reset role;
insert into public.trips (id, owner_id, name, budget_vnd, invite_token, invite_expires_at)
  values ('70000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000004',
          'Đông', 1, repeat('d', 43), now() + interval '7 days');
insert into public.trip_members (trip_id, user_id)
select '70000000-0000-4000-8000-000000000002',
       ('a0000000-0000-4000-8000-0000000000' || lpad(n::text, 2, '0'))::uuid
from generate_series(5, 10) as n;
insert into public.trip_members (trip_id, user_id)
  values ('70000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000002');

set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);
select throws_ok(
  $$select private.join_trip(repeat('d', 43))$$, 'ATP03', null, 'trip đủ 8 người: ATP03 trip-full'
);

-- ---------- anon ----------
set local role anon;
select set_config('request.jwt.claims', '{"role": "anon"}', true);
select throws_ok(
  $$select count(*) from public.trips$$, '42501', null, 'anon không đọc được trips'
);
select throws_ok(
  $$select private.join_trip(repeat('d', 43))$$, '42501', null, 'anon không gọi được join_trip'
);

select * from finish();
rollback;
