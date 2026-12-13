-- Chỉ api ghi được lịch (docs/contract/itineraries.md, phần mở đầu "Chỉ api ghi được lịch").
-- Một client gọi thẳng PostgREST chạy dưới `authenticated` mà không đánh dấu
-- `app.itinerary_writer`, nên mọi lệnh ghi phải bị từ chối, kể cả với lịch của chính mình.
-- Chạy trên Supabase local: supabase db start && supabase test db. Rollback ở cuối.
begin;
create extension if not exists pgtap with schema extensions;
select plan(8);

insert into auth.users (id, email, aud, role, raw_user_meta_data)
  values ('c0000000-0000-4000-8000-000000000001', 'api-only@test.local', 'authenticated',
          'authenticated', '{}');
insert into public.trips (id, owner_id, name, budget_vnd)
  values ('72000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000001',
          'Nhóm thử', 100000);
insert into public.places (id, name, category, category_vi, district, address, lat, lon,
                           coord_precision, description, indoor_outdoor, ticket_price_vnd,
                           price_level, typical_duration_min, opening_hours, checked_at,
                           verification)
  values ('p998', 'Quán thử', 'cafe', 'Cà phê', 'Quận 1', '1 Đường Thử', 10.77, 106.7, 'street',
          'Chỉ để test', 'indoor', 0, 1, 60, '{}'::jsonb, '2026-12-11', '{}'::jsonb)
  on conflict (id) do nothing;

-- Một lịch có sẵn, ghi như api ghi (có đánh dấu), để thử sửa và xoá.
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select set_config('app.itinerary_writer', 'api', true);
select lives_ok(
  $$insert into public.itineraries (user_id, title, day, start_time, end_time, people,
                                    budget_per_person_vnd, trip_id)
    values ('c0000000-0000-4000-8000-000000000001', 'Qua api', '2026-12-20', '08:00',
            '21:00', 1, 50000, '72000000-0000-4000-8000-000000000001');
    insert into public.itinerary_stops (itinerary_id, position, place_id, start_time, end_time)
    select id, 0, 'p998', '09:00', '10:00' from public.itineraries where title = 'Qua api'$$,
  'api (có đánh dấu) ghi được lịch và điểm dừng'
);

-- Từ đây là một client PostgREST: cùng người, cùng quyền, không có đánh dấu.
select set_config('app.itinerary_writer', '', true);
select throws_ok(
  $$insert into public.itineraries (user_id, title, day, start_time, end_time, people,
                                    budget_per_person_vnd, trip_id)
    values ('c0000000-0000-4000-8000-000000000001', 'Lách luật', '2026-12-20', '08:00',
            '21:00', 1, 999999999, '72000000-0000-4000-8000-000000000001')$$,
  '42501', null,
  'không tạo được lịch, kể cả vào nhóm của mình'
);
select throws_ok(
  $$update public.itineraries set budget_per_person_vnd = 999999999 where title = 'Qua api'$$,
  '42501', null,
  'không sửa được lịch của chính mình'
);
select throws_ok(
  $$update public.itineraries set trip_id = null where title = 'Qua api'$$,
  '42501', null,
  'không đưa lịch ra hay vào nhóm'
);
select throws_ok(
  $$insert into public.itinerary_stops (itinerary_id, position, place_id, start_time, end_time)
    select id, 1, 'p998', '23:00', '23:30' from public.itineraries where title = 'Qua api'$$,
  '42501', null,
  'không thêm được điểm dừng'
);
select throws_ok(
  $$delete from public.itinerary_stops
    where itinerary_id = (select id from public.itineraries where title = 'Qua api')$$,
  '42501', null,
  'không xoá được điểm dừng'
);
select throws_ok(
  $$delete from public.itineraries where title = 'Qua api'$$,
  '42501', null,
  'không xoá được lịch'
);

-- Khoá ngoại vẫn chạy: xoá nhóm thì lịch rời nhóm, không bị chặn.
reset role;
delete from public.trips where id = '72000000-0000-4000-8000-000000000001';
select is(
  (select trip_id from public.itineraries where title = 'Qua api'),
  null,
  'xoá nhóm thì lịch của nhóm rời nhóm (khoá ngoại không bị chặn)'
);

select * from finish();
rollback;
