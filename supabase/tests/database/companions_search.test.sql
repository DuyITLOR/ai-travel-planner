-- Tìm bạn đồng hành theo tên (supabase/migrations/*_search_companions.sql). Chạy trên Supabase local:
--   supabase db start && supabase test db
-- Mọi thứ trong một transaction và rollback ở cuối: không để lại dữ liệu.
begin;
create extension if not exists pgtap with schema extensions;
select plan(31);

-- A là người tìm. Những người còn lại mang chữ "zq" trong tên để không lẫn với dữ liệu có sẵn.
insert into auth.users (id, email, aud, role, raw_user_meta_data) values
  ('a0000000-0000-4000-8000-000000000001', 'a@test.local', 'authenticated', 'authenticated', '{}'),
  ('b0000000-0000-4000-8000-000000000002', 'b@test.local', 'authenticated', 'authenticated', '{}'),
  ('c0000000-0000-4000-8000-000000000003', 'c@test.local', 'authenticated', 'authenticated', '{}'),
  ('d0000000-0000-4000-8000-000000000004', 'd@test.local', 'authenticated', 'authenticated', '{}'),
  ('e0000000-0000-4000-8000-000000000005', 'e@test.local', 'authenticated', 'authenticated', '{}'),
  ('f0000000-0000-4000-8000-000000000006', 'f@test.local', 'authenticated', 'authenticated', '{}');
update public.profiles set display_name = 'Linh Zq'
  where id = 'a0000000-0000-4000-8000-000000000001';
update public.profiles set display_name = 'Tuấn Kiệt Zq'
  where id = 'b0000000-0000-4000-8000-000000000002';
update public.profiles set display_name = 'Đặng Tuấn Zq'
  where id = 'c0000000-0000-4000-8000-000000000003';
update public.profiles set display_name = 'Tuấn Riêng Tư Zq'
  where id = 'd0000000-0000-4000-8000-000000000004';
update public.profiles set display_name = 'Tuấn Bị Ẩn Zq', hidden_from_companions = true
  where id = 'e0000000-0000-4000-8000-000000000005';
update public.profiles set display_name = 'Zq 100%'
  where id = 'f0000000-0000-4000-8000-000000000006';
insert into public.travel_profiles (user_id, interests, is_public) values
  ('a0000000-0000-4000-8000-000000000001', '{cafe}', true),
  ('b0000000-0000-4000-8000-000000000002', '{cafe}', true),
  ('c0000000-0000-4000-8000-000000000003', '{cafe}', true),
  ('d0000000-0000-4000-8000-000000000004', '{cafe}', false),
  ('e0000000-0000-4000-8000-000000000005', '{cafe}', true),
  ('f0000000-0000-4000-8000-000000000006', '{cafe}', true);

select is(private.fold_name('Đặng TUẤN Kiệt'), 'dang tuan kiet', 'Bỏ dấu, chữ thường, đ thành d');
select is(
  private.fold_name(normalize('Nguyễn Ưởng', nfd)), 'nguyen uong', 'Tên lưu dạng NFD cũng bỏ dấu được'
);
select is(
  private.fold_name(U&'  Tuấn\00A0\3000 Kiệt\2003'), 'tuan kiet',
  'Khoảng trắng Unicode gộp thành một dấu cách, hai đầu thì bỏ'
);
select is(
  private.fold_name(U&'Tuấn\00A0Kiệt' collate "C"), 'tuan kiet', 'Dưới collation "C" cũng vậy'
);

-- Tên tìm được, theo thứ tự của hàm.
create function pg_temp.found(p_query text) returns text[]
language sql as $$
  select coalesce(array_agg(s.display_name order by s.ord), '{}')
  from private.search_companions(p_query) with ordinality
    as s (id, display_name, bio, avatar_path, interests, pace, daily_budget, free_times, ord);
$$;

-- ---------- Đăng nhập là A ----------
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);

select is(pg_temp.found('tuan kiet zq'), '{Tuấn Kiệt Zq}', 'Gõ không dấu tìm được tên có dấu');
select is(pg_temp.found('TUẤN KIỆT ZQ'), '{Tuấn Kiệt Zq}', 'Không phân biệt hoa thường');
select is(pg_temp.found('dang zq'), '{Đặng Tuấn Zq}', 'd khớp Đ');
select is(pg_temp.found('đang zq'), '{Đặng Tuấn Zq}', 'đ khớp Đ');
select is(pg_temp.found('  zq   kiet '), '{Tuấn Kiệt Zq}', 'Các từ ở vị trí nào cũng được');
select is(pg_temp.found('kiet zq hoa'), '{}', 'Mọi từ đều phải khớp');
select is(
  pg_temp.found('tuan zq'), '{Đặng Tuấn Zq,Tuấn Kiệt Zq}',
  'Không ai bắt đầu bằng cả cụm: xếp theo tên. Không có người riêng tư hay bị ẩn'
);
select is(
  pg_temp.found('zq'), '{Zq 100%,Đặng Tuấn Zq,Tuấn Kiệt Zq}', 'Tên bắt đầu bằng từ khoá xếp trước'
);
select is(pg_temp.found('rieng tu zq'), '{}', 'Người chưa công khai không hiện');
select is(pg_temp.found('bi an zq'), '{}', 'Người bị admin ẩn không hiện');
select is(pg_temp.found('linh zq'), '{}', 'Không trả về chính người gọi');
select is(pg_temp.found('zq 100%'), '{Zq 100%}', '% khớp chính nó');
select is(pg_temp.found('zq%kiet'), '{}', '% không phải ký tự đại diện');
select is(pg_temp.found('zq __'), '{}', '_ không phải ký tự đại diện');
select is(pg_temp.found(U&'\0300\0301'), '{}', 'q chỉ gồm dấu không khớp ai');
select is(
  pg_temp.found(U&'tuan\00A0kiet zq'), '{Tuấn Kiệt Zq}', 'Khoảng trắng không ngắt cũng tách từ'
);
select is(pg_temp.found('kiet kiet kiet zq'), '{Tuấn Kiệt Zq}', 'Từ lặp lại không đổi kết quả');
select is(pg_temp.found('   '), '{}', 'q trống không khớp ai');

-- ---------- Khoảng trắng trong tên đã lưu ----------
reset role;
update public.profiles set display_name = U&'  Zq \00A0 Vui'
  where id = 'f0000000-0000-4000-8000-000000000006';
update public.profiles set display_name = 'An Zq Vui'
  where id = 'c0000000-0000-4000-8000-000000000003';
set local role authenticated;
select is(
  pg_temp.found('zq vui'), array[U&'  Zq \00A0 Vui', 'An Zq Vui'],
  'Tên thừa khoảng trắng vẫn được tính là bắt đầu bằng từ khoá'
);
select is(pg_temp.found(U&'zq\3000 \00A0vui'), array[U&'  Zq \00A0 Vui', 'An Zq Vui'],
  'Khoảng trắng thừa trong q không đổi thứ tự');

-- ---------- Chặn, cả hai chiều ----------
insert into public.user_blocks (blocker_id, blocked_id)
  values ('a0000000-0000-4000-8000-000000000001', 'b0000000-0000-4000-8000-000000000002');
select is(pg_temp.found('kiet zq'), '{}', 'A không tìm được người A đã chặn');
select set_config('request.jwt.claims',
  '{"sub": "b0000000-0000-4000-8000-000000000002", "role": "authenticated"}', true);
select is(pg_temp.found('linh zq'), '{}', 'B không tìm được người đã chặn B');

-- ---------- D chưa công khai, E bị ẩn ----------
select set_config('request.jwt.claims',
  '{"sub": "d0000000-0000-4000-8000-000000000004", "role": "authenticated"}', true);
select is(pg_temp.found('zq'), '{}', 'Người chưa công khai không tìm được ai');
select set_config('request.jwt.claims',
  '{"sub": "e0000000-0000-4000-8000-000000000005", "role": "authenticated"}', true);
select is(pg_temp.found('linh zq'), '{Linh Zq}', 'Người bị ẩn vẫn tìm được người khác');

-- ---------- Giới hạn ----------
reset role;
insert into auth.users (id, email, aud, role, raw_user_meta_data)
  select ('90000000-0000-4000-8000-' || lpad(i::text, 12, '0'))::uuid, 'many' || i || '@test.local',
         'authenticated', 'authenticated', '{}'
  from generate_series(1, 25) i;
update public.profiles set display_name = 'Đông Zqx' where id::text like '90000000-0000-4000-8000-%';
insert into public.travel_profiles (user_id, interests, is_public)
  select id, '{cafe}', true from public.profiles where id::text like '90000000-0000-4000-8000-%';
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub": "a0000000-0000-4000-8000-000000000001", "role": "authenticated"}', true);
select is(
  (select array_agg(right(candidate_id::text, 2) order by candidate_id)
    from private.search_companions('dong zqx')),
  (select array_agg(lpad(i::text, 2, '0') order by i) from generate_series(1, 21) i),
  'Tối đa 21 dòng, trùng tên thì id nhỏ trước'
);

-- ---------- Khách ----------
reset role;
select is(
  has_function_privilege('anon', 'private.search_companions(text)', 'execute'), false,
  'Khách không gọi được hàm tìm'
);
select is(
  has_function_privilege('authenticated', 'private.fold_name(text)', 'execute'), false,
  'fold_name không cấp riêng cho ai'
);

select * from finish();
rollback;
