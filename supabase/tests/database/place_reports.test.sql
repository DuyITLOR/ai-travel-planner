-- Báo sai thông tin địa điểm (supabase/migrations/*_create_place_reports.sql). Chạy trên Supabase local:
--   supabase db start && supabase test db
begin;
create extension if not exists pgtap with schema extensions;
select plan(8);

insert into auth.users (id, email, aud, role, raw_user_meta_data) values
  ('a0000000-0000-4000-8000-000000000001', 'a@test.local', 'authenticated', 'authenticated', '{}');
insert into public.places (id, name, category, category_vi, district, address, lat, lon,
  coord_precision, description, indoor_outdoor, ticket_price_vnd, price_level,
  typical_duration_min, opening_hours, checked_at, verification)
values ('p999', 'Quán thử', 'cafe', 'Cà phê', 'Quận 1', '1 Lê Lợi', 10.77, 106.7, 'poi', 'Thử',
  'indoor', 0, 1, 60, '{}', '2026-12-01', '{}')
on conflict (id) do nothing;

select lives_ok(
  $$insert into public.place_reports (place_id, reporter_id, reason)
    values ('p999', 'a0000000-0000-4000-8000-000000000001', 'closed')$$,
  'api ghi báo cáo bằng vai trò của mình'
);
select throws_ok(
  $$insert into public.place_reports (place_id, reporter_id, reason)
    values ('p999', 'a0000000-0000-4000-8000-000000000001', 'closed')$$,
  '23505', null, 'Một báo cáo đang chờ cho mỗi người, địa điểm và lỗi'
);
update public.place_reports set status = 'resolved' where place_id = 'p999';
select lives_ok(
  $$insert into public.place_reports (place_id, reporter_id, reason)
    values ('p999', 'a0000000-0000-4000-8000-000000000001', 'closed')$$,
  'Báo cáo cũ đã xử lý thì báo lại được'
);
select throws_ok(
  $$insert into public.place_reports (place_id, reporter_id, reason)
    values ('p999', 'a0000000-0000-4000-8000-000000000001', 'other')$$,
  '23514', null, 'Lỗi khác phải có ghi chú'
);

set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select throws_ok(
  'select * from public.place_reports', '42501', null, 'Người dùng không đọc thẳng bảng báo cáo'
);
select throws_ok(
  $$insert into public.place_reports (place_id, reporter_id, reason)
    values ('p999', 'a0000000-0000-4000-8000-000000000001', 'wrong_price')$$,
  '42501', null, 'Người dùng không ghi thẳng bảng báo cáo'
);
select throws_ok(
  $$update public.place_reports set status = 'dismissed'$$,
  '42501', null, 'Người dùng không tự xử lý báo cáo'
);
set local role anon;
select throws_ok(
  'select * from public.place_reports', '42501', null, 'Khách không đọc được bảng báo cáo'
);

select * from finish();
rollback;
