-- Quyền của F7 Bài đăng (RLS + quyền cột + storage). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(19);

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
  $$insert into public.posts (author_id, body, image_path)
    values ('a0000000-0000-4000-8000-000000000001', 'ảnh',
            'b0000000-0000-4000-8000-000000000002/x.jpg')$$,
  '42501', null,
  'A không gắn được ảnh nằm trong thư mục của B'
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
