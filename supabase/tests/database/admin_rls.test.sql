-- Quyền của F9 Quản trị (supabase/migrations/*_create_admin.sql). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(36);

-- A thường, B là doanh nghiệp đã duyệt, C thường (chưa có hồ sơ du lịch). Trigger tạo profile khi thêm
-- vào auth.users.
insert into auth.users (id, email, aud, role, raw_user_meta_data) values
  ('a0000000-0000-4000-8000-000000000001', 'a@test.local', 'authenticated', 'authenticated', '{}'),
  ('b0000000-0000-4000-8000-000000000002', 'b@test.local', 'authenticated', 'authenticated', '{}'),
  ('c0000000-0000-4000-8000-000000000003', 'c@test.local', 'authenticated', 'authenticated', '{}');
update public.profiles set is_verified_business = true
  where id = 'b0000000-0000-4000-8000-000000000002';
insert into public.travel_profiles (user_id, interests, is_public)
  values ('a0000000-0000-4000-8000-000000000001', '{cafe}', true);
-- updated_at đặt về quá khứ: now() không đổi trong transaction, nên chỉ vậy mới thấy được nếu admin
-- xử lý mà updated_at bị đổi.
insert into public.user_reports (reporter_id, reported_id, reason, created_at, updated_at)
  values ('a0000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000003', 'spam',
          '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');

-- ---------- Đăng nhập là B ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);

select lives_ok(
  $$insert into public.posts (author_id, kind, body)
    values ('b0000000-0000-4000-8000-000000000002', 'promo', 'quảng cáo của B')$$,
  'B đăng bài quảng bá'
);
select lives_ok(
  $$insert into public.posts (author_id, kind, body)
    values ('b0000000-0000-4000-8000-000000000002', 'promo', 'quảng cáo vẫn chờ')$$,
  'B đăng bài quảng bá thứ hai'
);
select is(
  (select status from public.posts where body = 'quảng cáo của B'),
  'pending',
  'Bài quảng bá mới chờ duyệt, và tác giả thấy bài của mình'
);
-- Id của bài, để A (không đọc được bài) vẫn nhắm tới nó ở dưới.
select set_config('test.promo_id',
  (select id::text from public.posts where body = 'quảng cáo của B'), true);
select throws_ok(
  $$insert into public.posts (author_id, kind, body, status)
    values ('b0000000-0000-4000-8000-000000000002', 'promo', 'tự duyệt', 'approved')$$,
  '42501', null,
  'B không tự đặt status khi đăng'
);
select throws_ok(
  $$update public.posts set status = 'approved' where body = 'quảng cáo của B'$$,
  '42501', null,
  'B không tự duyệt bài của mình'
);
select throws_ok(
  $$insert into public.business_applications (user_id, business_name, contact)
    values ('b0000000-0000-4000-8000-000000000002', 'Phở Hoà', '0901')$$,
  '42501', null,
  'Doanh nghiệp đã duyệt không nộp đơn nữa'
);

-- ---------- Đăng nhập là A ----------
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select lives_ok(
  $$insert into public.posts (author_id, body)
    values ('a0000000-0000-4000-8000-000000000001', 'khoảnh khắc của A')$$,
  'A đăng bài khoảnh khắc'
);
select is(
  (select status from public.posts where body = 'khoảnh khắc của A'),
  'approved',
  'Bài khoảnh khắc không cần duyệt'
);
select is(
  (select count(*)::int from public.posts where body = 'quảng cáo của B'),
  0,
  'A không đọc được bài chờ duyệt của B'
);
select throws_ok(
  $$insert into public.post_likes (post_id, user_id)
    values (current_setting('test.promo_id')::uuid, 'a0000000-0000-4000-8000-000000000001')$$,
  '42501', null,
  'A không thích được bài chờ duyệt của B'
);
select throws_ok(
  $$insert into public.post_comments (post_id, author_id, body)
    values (current_setting('test.promo_id')::uuid, 'a0000000-0000-4000-8000-000000000001', 'hay')$$,
  '42501', null,
  'A không bình luận được bài chờ duyệt của B'
);
select throws_ok(
  $$update public.profiles set is_admin = true where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự thành admin'
);
select throws_ok(
  $$update public.profiles set is_verified_business = true
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự thành doanh nghiệp'
);
select throws_ok(
  $$update public.profiles set hidden_from_companions = false
    where id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự gỡ cờ ẩn của mình'
);
select throws_ok(
  $$select is_admin from public.profiles$$,
  '42501', null,
  'A không đọc được ai là admin'
);
select is(
  private.is_admin(),
  false,
  'private.is_admin() cho A biết A không phải admin'
);
select throws_ok(
  $$select review_note from public.posts$$,
  '42501', null,
  'A không đọc thẳng được ghi chú duyệt bài'
);
select throws_ok(
  $$update public.user_reports set status = 'resolved'
    where reporter_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'Người báo không tự đổi trạng thái báo cáo'
);
select throws_ok(
  $$select resolution_note from public.user_reports$$,
  '42501', null,
  'Người báo không đọc được ghi chú xử lý của admin'
);
select lives_ok(
  $$insert into public.business_applications (user_id, business_name, contact)
    values ('a0000000-0000-4000-8000-000000000001', 'Cà phê Phố Cũ', '0901 234 567')$$,
  'A nộp đơn doanh nghiệp'
);
select is(
  (select status from public.business_applications
    where user_id = 'a0000000-0000-4000-8000-000000000001'),
  'pending',
  'Đơn mới chờ duyệt'
);
select throws_ok(
  $$insert into public.business_applications (user_id, business_name, contact)
    values ('a0000000-0000-4000-8000-000000000001', 'Lần hai', '0901')$$,
  '23505', null,
  'Mỗi người một đơn đang chờ'
);
select throws_ok(
  $$insert into public.business_applications (user_id, business_name, contact, status)
    values ('a0000000-0000-4000-8000-000000000001', 'Tự duyệt', '0901', 'approved')$$,
  '42501', null,
  'A không tự đặt trạng thái đơn'
);
select throws_ok(
  $$insert into public.business_applications (user_id, business_name, contact)
    values ('c0000000-0000-4000-8000-000000000003', 'Giả mạo', '0901')$$,
  '42501', null,
  'A không nộp đơn dưới tên C'
);
select throws_ok(
  $$update public.business_applications set status = 'approved'
    where user_id = 'a0000000-0000-4000-8000-000000000001'$$,
  '42501', null,
  'A không tự duyệt đơn của mình'
);

-- ---------- Đăng nhập là C ----------
select set_config('request.jwt.claims',
  '{"sub": "c0000000-0000-4000-8000-000000000003", "role": "authenticated"}', true);

select is(
  (select count(*)::int from public.business_applications),
  0,
  'C không đọc được đơn của A'
);

-- ---------- api (vai trò postgres): admin xử lý ----------
-- C bị ẩn khi chưa có hồ sơ du lịch; tạo hồ sơ và bật công khai sau đó vẫn không hiện.
reset role;
update public.posts
  set status = 'rejected', review_note = 'Thiếu giấy phép', reviewed_at = now()
  where body = 'quảng cáo của B';
update public.user_reports
  set status = 'resolved', resolution_note = 'Đã ẩn', resolved_at = now()
  where reporter_id = 'a0000000-0000-4000-8000-000000000001';
update public.profiles set hidden_from_companions = true
  where id = 'c0000000-0000-4000-8000-000000000003';
insert into public.travel_profiles (user_id, interests, is_public)
  values ('c0000000-0000-4000-8000-000000000003', '{cafe}', true);

select is(
  (select updated_at from public.user_reports
    where reporter_id = 'a0000000-0000-4000-8000-000000000001'),
  '2026-01-01T00:00:00Z'::timestamptz,
  'Admin xử lý báo cáo không đổi updated_at của người báo'
);

-- ---------- B đọc lý do bị từ chối ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);

select is(
  private.own_review_note(current_setting('test.promo_id')::uuid),
  'Thiếu giấy phép',
  'Tác giả đọc được lý do bài bị từ chối'
);

-- ---------- A ----------
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select is(
  private.own_review_note(current_setting('test.promo_id')::uuid),
  null,
  'Người khác không đọc được lý do từ chối'
);
select is(
  (select count(*)::int from private.companion_candidates()
    where candidate_id = 'c0000000-0000-4000-8000-000000000003'),
  0,
  'Tài khoản bị ẩn không có trong gợi ý, kể cả khi hồ sơ du lịch tạo sau và đang công khai'
);
select lives_ok(
  $$update public.user_reports set reason = 'harassment'
    where reporter_id = 'a0000000-0000-4000-8000-000000000001'$$,
  'A báo cáo lại'
);
select is(
  (select status from public.user_reports where reporter_id = 'a0000000-0000-4000-8000-000000000001'),
  'open',
  'Báo cáo lại đưa báo cáo đã xử lý về open'
);

-- ---------- Khách ----------
-- Lúc này B còn một bài chờ duyệt và một bài bị từ chối.
reset role;
set local role anon;
select set_config('request.jwt.claims', '{"role": "anon"}', true);

select is(
  (select count(*)::int from public.posts where body in ('quảng cáo của B', 'quảng cáo vẫn chờ')),
  0,
  'Khách không đọc được bài chờ duyệt hay bị từ chối'
);
select is(
  (select count(*)::int from public.posts where body = 'khoảnh khắc của A'),
  1,
  'Khách vẫn đọc được bài đã duyệt'
);
select throws_ok(
  $$select is_admin from public.profiles$$,
  '42501', null,
  'Khách không đọc được ai là admin'
);
select throws_ok(
  $$select reviewed_by from public.posts$$,
  '42501', null,
  'Khách không đọc được ai đã duyệt bài'
);

select * from finish();
rollback;
