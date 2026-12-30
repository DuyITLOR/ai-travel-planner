-- Quyền của F7 Bài đăng (RLS + quyền cột + storage). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(35);

-- Người dùng thử: A thường, B là doanh nghiệp đã duyệt. Trigger tạo profile khi thêm vào auth.users.
insert into auth.users (id, email, aud, role, raw_user_meta_data) values
  ('a0000000-0000-4000-8000-000000000001', 'a@test.local', 'authenticated', 'authenticated', '{}'),
  ('b0000000-0000-4000-8000-000000000002', 'b@test.local', 'authenticated', 'authenticated',
   '{"full_name": "Phở Hoà"}');
update public.profiles set is_verified_business = true
  where id = 'b0000000-0000-4000-8000-000000000002';

select is(
  (select display_name from public.profiles where id = 'a0000000-0000-4000-8000-000000000001'),
  'Thành viên',
  'trigger tạo hồ sơ "Thành viên" khi không có tên'
);
select is(
  (select display_name from public.profiles where id = 'b0000000-0000-4000-8000-000000000002'),
  'Phở Hoà',
  'trigger lấy tên từ full_name'
);

-- Ba địa điểm cho phần hành trình: A đã check-in p996, p997; B đã check-in p998.
insert into public.places (id, name, category, category_vi, district, address, lat, lon,
                           coord_precision, description, indoor_outdoor, ticket_price_vnd,
                           price_level, typical_duration_min, opening_hours, checked_at,
                           verification)
  select id, 'Quán thử', 'cafe', 'Cà phê', 'Quận 1', '1 Đường Thử', 10.77, 106.7, 'street',
         'Chỉ để test', 'indoor', 0, 1, 60, '{}'::jsonb, '2026-12-11', '{}'::jsonb
  from unnest(array['p996', 'p997', 'p998']) as id
  on conflict (id) do nothing;
insert into public.place_visits (user_id, place_id) values
  ('a0000000-0000-4000-8000-000000000001', 'p996'),
  ('a0000000-0000-4000-8000-000000000001', 'p997'),
  ('b0000000-0000-4000-8000-000000000002', 'p998');

-- ---------- Đăng nhập là A ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select lives_ok(
  $$insert into public.posts (author_id, body)
    values ('a0000000-0000-4000-8000-000000000001', 'bài của A')$$,
  'A đăng bài của chính mình'
);
select throws_ok(
  $$insert into public.posts (author_id, body)
    values ('b0000000-0000-4000-8000-000000000002', 'giả mạo')$$,
  '42501', null,
  'A không đăng được dưới tên B'
);
select throws_ok(
  $$insert into public.posts (author_id, kind, body)
    values ('a0000000-0000-4000-8000-000000000001', 'promo', 'quảng cáo')$$,
  '42501', null,
  'A chưa duyệt doanh nghiệp không đăng được bài quảng bá'
);
select throws_ok(
  $$insert into public.posts (author_id, body, image_paths)
    values ('a0000000-0000-4000-8000-000000000001', 'ảnh',
            array['a0000000-0000-4000-8000-000000000001/own.jpg',
                  'b0000000-0000-4000-8000-000000000002/x.jpg'])$$,
  '42501', null,
  'A không gắn được ảnh nằm trong thư mục của B, kể cả lẫn với ảnh của mình'
);
select lives_ok(
  $$insert into public.posts (author_id, body, image_paths)
    values ('a0000000-0000-4000-8000-000000000001', 'hai ảnh',
            array['a0000000-0000-4000-8000-000000000001/1.jpg',
                  'a0000000-0000-4000-8000-000000000001/2.png'])$$,
  'A đăng bài có hai ảnh trong thư mục của mình'
);
select is(
  (select image_path from public.posts where body = 'hai ảnh'),
  'a0000000-0000-4000-8000-000000000001/1.jpg',
  'Bài nhiều ảnh: image_path (cho api bản cũ) là ảnh đầu'
);
select lives_ok(
  $$insert into public.posts (author_id, body, image_path)
    values ('a0000000-0000-4000-8000-000000000001', 'api cũ',
            'a0000000-0000-4000-8000-000000000001/old.jpg')$$,
  'api bản cũ vẫn đăng được bài một ảnh qua image_path'
);
select is(
  (select image_paths from public.posts where body = 'api cũ'),
  array['a0000000-0000-4000-8000-000000000001/old.jpg'],
  'Bài từ api bản cũ: trigger chép image_path sang image_paths'
);
select throws_ok(
  $$insert into public.posts (author_id, body, image_paths)
    values ('a0000000-0000-4000-8000-000000000001', 'năm ảnh',
            array['a0000000-0000-4000-8000-000000000001/1.jpg',
                  'a0000000-0000-4000-8000-000000000001/2.jpg',
                  'a0000000-0000-4000-8000-000000000001/3.jpg',
                  'a0000000-0000-4000-8000-000000000001/4.jpg',
                  'a0000000-0000-4000-8000-000000000001/5.jpg'])$$,
  '23514', null,
  'Một bài không quá 4 ảnh'
);
select throws_ok(
  $$insert into public.posts (author_id, body, image_paths)
    values ('a0000000-0000-4000-8000-000000000001', 'trùng',
            array['a0000000-0000-4000-8000-000000000001/1.jpg',
                  'a0000000-0000-4000-8000-000000000001/1.jpg'])$$,
  '23514', null,
  'Một bài không có hai ảnh trùng đường dẫn'
);
select lives_ok(
  $$insert into public.posts (author_id, body, journey_place_ids)
    values ('a0000000-0000-4000-8000-000000000001', 'hành trình', array['p997', 'p996'])$$,
  'A chia sẻ hành trình qua các nơi A đã check-in'
);
select is(
  (select journey_place_ids from public.posts where body = 'hành trình'),
  array['p997', 'p996'],
  'Hành trình giữ đúng thứ tự A gửi'
);
select throws_ok(
  $$insert into public.posts (author_id, body, journey_place_ids)
    values ('a0000000-0000-4000-8000-000000000001', 'nơi của B', array['p996', 'p998'])$$,
  '42501', null,
  'A không chia sẻ được nơi chỉ B đã check-in'
);
select throws_ok(
  $$insert into public.posts (author_id, body, journey_place_ids)
    values ('a0000000-0000-4000-8000-000000000001', 'một nơi', array['p996'])$$,
  '23514', null,
  'Hành trình có ít nhất 2 nơi'
);
select throws_ok(
  $$insert into public.posts (author_id, body, journey_place_ids)
    values ('a0000000-0000-4000-8000-000000000001', 'trùng nơi', array['p996', 'p996'])$$,
  '23514', null,
  'Hành trình không có nơi trùng'
);
select throws_ok(
  $$insert into public.posts (id, author_id, body)
    values (gen_random_uuid(), 'a0000000-0000-4000-8000-000000000001', 'tự chọn id')$$,
  '42501', null,
  'A không tự chọn id của bài'
);
select throws_ok(
  $$insert into public.posts (author_id, body, created_at)
    values ('a0000000-0000-4000-8000-000000000001', 'ghim', '9999-01-01')$$,
  '42501', null,
  'A không tự đặt created_at để ghim bài lên đầu bảng tin'
);
select throws_ok(
  $$insert into public.post_comments (post_id, author_id, body, created_at)
    values ((select id from public.posts where body = 'bài của A'), 'a0000000-0000-4000-8000-000000000001',
            'cũ', '2000-01-01')$$,
  '42501', null,
  'A không tự đặt created_at của bình luận'
);
select throws_ok(
  $$update public.profiles set is_verified_business = true
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự bật cờ doanh nghiệp'
);
select lives_ok(
  $$update public.profiles set display_name = 'Linh'
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  'A đổi được tên hiển thị của mình'
);
select lives_ok(
  $$update public.profiles
    set bio = 'Mê cà phê sáng.', avatar_path = 'a0000000-0000-4000-8000-000000000001/me.jpg'
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  'A đổi được giới thiệu và ảnh đại diện của mình'
);
select throws_ok(
  $$update public.profiles set avatar_path = 'b0000000-0000-4000-8000-000000000002/x.jpg'
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'Ảnh đại diện của A phải nằm trong thư mục của A'
);
select throws_ok(
  $$update public.profiles set bio = repeat('a', 161)
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '23514', null,
  'Giới thiệu tối đa 160 ký tự'
);
select lives_ok(
  $$insert into public.post_likes (post_id, user_id)
    values ((select id from public.posts where body = 'bài của A'), 'a0000000-0000-4000-8000-000000000001')$$,
  'A thích bài'
);
select throws_ok(
  $$insert into public.post_likes (post_id, user_id)
    values ((select id from public.posts where body = 'bài của A'), 'b0000000-0000-4000-8000-000000000002')$$,
  '42501', null,
  'A không thích hộ B'
);
select lives_ok(
  $$insert into storage.objects (bucket_id, name)
    values ('post-images', 'a0000000-0000-4000-8000-000000000001/own.jpg')$$,
  'A tải ảnh vào thư mục của mình'
);
select throws_ok(
  $$insert into storage.objects (bucket_id, name)
    values ('post-images', 'b0000000-0000-4000-8000-000000000002/x.jpg')$$,
  '42501', null,
  'A không tải ảnh vào thư mục của B'
);
select lives_ok(
  $$insert into storage.objects (bucket_id, name)
    values ('avatars', 'a0000000-0000-4000-8000-000000000001/me.jpg')$$,
  'A tải ảnh đại diện vào thư mục của mình'
);
select throws_ok(
  $$insert into storage.objects (bucket_id, name)
    values ('avatars', 'b0000000-0000-4000-8000-000000000002/me.jpg')$$,
  '42501', null,
  'A không tải ảnh đại diện vào thư mục của B'
);

-- ---------- Đăng nhập là B ----------
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);

select results_eq(
  $$with d as (delete from public.posts where id = (select id from public.posts where body = 'bài của A')
     returning 1) select count(*)::int from d$$,
  $$values (0)$$,
  'B không xoá được bài của A'
);
select lives_ok(
  $$insert into public.posts (author_id, kind, body)
    values ('b0000000-0000-4000-8000-000000000002', 'promo', 'Nhóm 4 người tặng quẩy')$$,
  'B (doanh nghiệp đã duyệt) đăng được bài quảng bá'
);

-- ---------- Khách chưa đăng nhập ----------
reset role;
set local role anon;
select set_config('request.jwt.claims', '{"role": "anon"}', true);

select throws_ok(
  $$insert into public.posts (author_id, body)
    values ('a0000000-0000-4000-8000-000000000001', 'ẩn danh')$$,
  '42501', null,
  'Khách không đăng được bài'
);
select is(
  (select count(*)::int from public.posts where id = (select id from public.posts where body = 'bài của A')),
  1,
  'Khách vẫn đọc được bảng tin'
);

select * from finish();
rollback;
