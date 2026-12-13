-- Lịch đã lưu vào nhóm (docs/contract/itineraries.md mục 3.2 "Lưu vào nhóm", 4.4–4.7).
-- Chạy trên Supabase local: supabase db start && supabase test db. Rollback ở cuối.
begin;
create extension if not exists pgtap with schema extensions;
select plan(11);

-- A tạo nhóm, B là thành viên, C là người ngoài.
insert into auth.users (id, email, aud, role, raw_user_meta_data)
select ('b0000000-0000-4000-8000-0000000000' || lpad(n::text, 2, '0'))::uuid,
       'it' || n || '@test.local', 'authenticated', 'authenticated', '{}'
from generate_series(1, 3) as n;
insert into public.trips (id, owner_id, name, budget_vnd)
  values ('71000000-0000-4000-8000-000000000001', 'b0000000-0000-4000-8000-000000000001',
          'Nhóm thử', 3000000);
insert into public.trip_members (trip_id, user_id)
  values ('71000000-0000-4000-8000-000000000001', 'b0000000-0000-4000-8000-000000000002');

-- Một địa điểm cho điểm dừng; database local có thể chưa nạp dữ liệu địa điểm.
insert into public.places (id, name, category, category_vi, district, address, lat, lon,
                           coord_precision, description, indoor_outdoor, ticket_price_vnd,
                           price_level, typical_duration_min, opening_hours, checked_at,
                           verification)
  values ('p999', 'Quán thử', 'cafe', 'Cà phê', 'Quận 1', '1 Đường Thử', 10.77, 106.7, 'street',
          'Chỉ để test', 'indoor', 0, 1, 60, '{}'::jsonb, '2026-12-11', '{}'::jsonb)
  on conflict (id) do nothing;

-- Các lệnh ghi dưới đây là của api (chỉ api ghi được lịch, xem itineraries_api_only.test.sql),
-- nên đánh dấu như api đánh dấu; RLS vẫn quyết định ai ghi được gì.
select set_config('app.itinerary_writer', 'api', true);

-- ---------- A lưu lịch vào nhóm ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select lives_ok(
  $$insert into public.itineraries (user_id, title, day, start_time, end_time, people,
                                    budget_per_person_vnd, trip_id)
    values ('b0000000-0000-4000-8000-000000000001',
            'Lịch nhóm', '2026-12-20', '08:00', '21:00', 2, 500000,
            '71000000-0000-4000-8000-000000000001')$$,
  'thành viên lưu lịch vào nhóm của mình'
);
select lives_ok(
  $$insert into public.itinerary_stops (itinerary_id, position, place_id, start_time, end_time)
    select (select id from public.itineraries where title = 'Lịch nhóm'), 0,
           'p999', '09:00', '10:00'$$,
  'và thêm điểm dừng cho lịch đó'
);
select lives_ok(
  $$insert into public.itineraries (user_id, title, day, start_time, end_time, people,
                                    budget_per_person_vnd)
    values ('b0000000-0000-4000-8000-000000000001',
            'Lịch riêng', '2026-12-20', '08:00', '21:00', 1, 500000)$$,
  'lịch không có nhóm vẫn lưu được'
);

-- ---------- C, người ngoài ----------
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);
select throws_ok(
  $$insert into public.itineraries (user_id, title, day, start_time, end_time, people,
                                    budget_per_person_vnd, trip_id)
    values ('b0000000-0000-4000-8000-000000000003', 'Chen vào', '2026-12-20', '08:00',
            '21:00', 1, 1, '71000000-0000-4000-8000-000000000001')$$,
  '42501', null,
  'người ngoài không lưu được lịch vào nhóm'
);
select is(
  (select count(*)::int from public.itineraries
   where trip_id = '71000000-0000-4000-8000-000000000001'),
  0,
  'người ngoài không thấy lịch của nhóm'
);
select is(
  (select count(*)::int from public.itinerary_stops
   where itinerary_id = (select id from public.itineraries where title = 'Lịch nhóm')),
  0,
  'người ngoài không thấy điểm dừng của lịch nhóm'
);

-- ---------- B, thành viên ----------
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);
select is(
  (select array_agg(title order by title) from public.itineraries),
  array['Lịch nhóm']::text[],
  'thành viên thấy lịch của nhóm, không thấy lịch riêng của A'
);
select is(
  (select count(*)::int from public.itinerary_stops
   where itinerary_id = (select id from public.itineraries where title = 'Lịch nhóm')),
  1,
  'thành viên đọc được điểm dừng của lịch nhóm'
);
update public.itineraries set title = 'Đổi tên' where title = 'Lịch nhóm';
delete from public.itineraries where title = 'Lịch nhóm';
reset role;
select is(
  (select count(*)::int from public.itineraries where title = 'Lịch nhóm'),
  1,
  'thành viên không sửa, không xoá được lịch của người khác'
);

-- ---------- A đưa lịch riêng vào nhóm không phải của mình ----------
insert into public.trips (id, owner_id, name, budget_vnd)
  values ('71000000-0000-4000-8000-000000000002', 'b0000000-0000-4000-8000-000000000003',
          'Nhóm của C', 1);
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select throws_ok(
  $$update public.itineraries set trip_id = '71000000-0000-4000-8000-000000000002'
    where title = 'Lịch riêng'$$,
  '42501', null,
  'không chuyển lịch vào nhóm mình không ở trong'
);
select lives_ok(
  $$update public.itineraries set trip_id = '71000000-0000-4000-8000-000000000001'
    where title = 'Lịch riêng'$$,
  'chuyển lịch riêng vào nhóm của mình được'
);

select * from finish();
rollback;
