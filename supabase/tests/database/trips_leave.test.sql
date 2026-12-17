-- Rời trip, mời ra, chuyển quyền, xoá trip (docs/contract/trips.md 4.8-4.10; migration
-- *_trips_leave_remove_delete.sql). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(26);

-- A tạo trip, B, C, E là thành viên, D là người ngoài.
insert into auth.users (id, email, aud, role, raw_user_meta_data)
select ('c0000000-0000-4000-8000-0000000000' || lpad(n::text, 2, '0'))::uuid,
       'leave' || n || '@test.local', 'authenticated', 'authenticated', '{}'
from generate_series(1, 5) as n;

insert into public.trips (id, owner_id, name, budget_vnd)
values ('72000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000001',
        'Rời nhóm', 4000000);
insert into public.trip_members (trip_id, user_id)
values ('72000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000002'),
       ('72000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000003'),
       ('72000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000005');

-- 01: lịch của B trong trip, 02: lịch riêng của B, 03: của C trong trip, 04: của E trong trip.
-- Ghi như api ghi (có dấu, *_itineraries_only_through_api.sql), rồi bỏ dấu.
select set_config('app.itinerary_writer', 'api', true);
insert into public.itineraries (id, user_id, title, day, start_time, end_time, people,
                                budget_per_person_vnd, trip_id)
values
  ('73000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000002',
   'B trong nhóm', '2026-12-20', '08:00', '21:00', 4, 500000, '72000000-0000-4000-8000-000000000001'),
  ('73000000-0000-4000-8000-000000000002', 'c0000000-0000-4000-8000-000000000002',
   'B riêng', '2026-12-20', '08:00', '21:00', 1, 500000, null),
  ('73000000-0000-4000-8000-000000000003', 'c0000000-0000-4000-8000-000000000003',
   'C trong nhóm', '2026-12-20', '08:00', '21:00', 4, 500000, '72000000-0000-4000-8000-000000000001'),
  ('73000000-0000-4000-8000-000000000004', 'c0000000-0000-4000-8000-000000000005',
   'E trong nhóm', '2026-12-20', '08:00', '21:00', 4, 500000, '72000000-0000-4000-8000-000000000001');
select set_config('app.itinerary_writer', '', true);

-- ---------- người ngoài ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000004", "role": "authenticated"}', true);
select throws_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000002')$$,
  '42501', null, 'người ngoài không mời ai ra được'
);

-- ---------- thành viên không phải người tạo ----------
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);
select throws_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000003')$$,
  '42501', null, 'thành viên không mời người khác ra'
);
select throws_ok(
  $$select private.transfer_trip('72000000-0000-4000-8000-000000000001',
                                 'c0000000-0000-4000-8000-000000000002')$$,
  '42501', null, 'thành viên không tự nhận quyền'
);
select throws_ok(
  $$select private.delete_trip('72000000-0000-4000-8000-000000000001')$$,
  '42501', null, 'thành viên không xoá được trip'
);
select throws_ok(
  $$delete from public.trips where id = '72000000-0000-4000-8000-000000000001'$$,
  '42501', null, 'không ai xoá thẳng bảng trips'
);
select throws_ok(
  $$update public.trips set owner_id = 'c0000000-0000-4000-8000-000000000002'
    where id = '72000000-0000-4000-8000-000000000001'$$,
  '42501', null, 'không ai đổi thẳng owner_id'
);

-- ---------- người tạo ----------
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select throws_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000001')$$,
  'ATP06', null, 'người tạo không rời trip khi còn giữ quyền'
);
select throws_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000004')$$,
  'ATP05', null, 'mời ra một người không ở trong trip là member-not-found'
);
select throws_ok(
  $$select private.transfer_trip('72000000-0000-4000-8000-000000000001',
                                 'c0000000-0000-4000-8000-000000000004')$$,
  'ATP05', null, 'chuyển quyền cho người ngoài là member-not-found'
);
select throws_ok(
  $$delete from public.trip_members
    where trip_id = '72000000-0000-4000-8000-000000000001'
      and user_id = 'c0000000-0000-4000-8000-000000000002'$$,
  '42501', null, 'không ai xoá thẳng bảng trip_members'
);

-- ---------- B rời trip ----------
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);
select lives_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000002')$$,
  'B rời trip'
);
select is(
  current_setting('app.itinerary_writer', true), '',
  'hàm trả lại dấu api như cũ: lệnh sau trong transaction vẫn không ghi được lịch'
);
reset role;
select is(
  (select count(*) from public.trip_members
    where trip_id = '72000000-0000-4000-8000-000000000001'
      and user_id = 'c0000000-0000-4000-8000-000000000002'),
  0::bigint, 'B không còn là thành viên'
);
select ok(
  not exists (select 1 from public.itineraries where id = '73000000-0000-4000-8000-000000000001'),
  'lịch B đã lưu vào trip bị xoá'
);
select ok(
  exists (select 1 from public.itineraries where id = '73000000-0000-4000-8000-000000000002'),
  'lịch riêng của B còn nguyên'
);
select ok(
  exists (select 1 from public.itineraries where id = '73000000-0000-4000-8000-000000000003'),
  'lịch của C trong trip còn nguyên'
);

-- ---------- A mời E ra ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select lives_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000005')$$,
  'người tạo mời E ra'
);
reset role;
select ok(
  not exists (select 1 from public.trip_members
               where trip_id = '72000000-0000-4000-8000-000000000001'
                 and user_id = 'c0000000-0000-4000-8000-000000000005')
  and not exists (select 1 from public.itineraries
                   where id = '73000000-0000-4000-8000-000000000004'),
  'E ra khỏi trip cùng lịch E đã lưu vào trip'
);

-- ---------- A chuyển quyền cho C rồi rời trip ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select lives_ok(
  $$select private.transfer_trip('72000000-0000-4000-8000-000000000001',
                                 'c0000000-0000-4000-8000-000000000003')$$,
  'người tạo chuyển quyền cho C'
);
reset role;
select is(
  (select owner_id from public.trips where id = '72000000-0000-4000-8000-000000000001'),
  'c0000000-0000-4000-8000-000000000003'::uuid, 'C là người tạo mới'
);
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select throws_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000003')$$,
  '42501', null, 'người tạo cũ không còn mời ai ra được'
);
select lives_ok(
  $$select private.remove_trip_member('72000000-0000-4000-8000-000000000001',
                                      'c0000000-0000-4000-8000-000000000001')$$,
  'người tạo cũ rời trip được'
);

-- ---------- C xoá trip ----------
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);
select lives_ok(
  $$select private.delete_trip('72000000-0000-4000-8000-000000000001')$$,
  'người tạo xoá trip'
);
reset role;
select ok(
  not exists (select 1 from public.trips where id = '72000000-0000-4000-8000-000000000001'),
  'trip đã bị xoá'
);
select ok(
  not exists (select 1 from public.itineraries where id = '73000000-0000-4000-8000-000000000003'),
  'lịch của trip bị xoá theo'
);
select ok(
  exists (select 1 from public.itineraries where id = '73000000-0000-4000-8000-000000000002'),
  'lịch riêng không thuộc trip nào vẫn còn'
);

select * from finish();
rollback;
