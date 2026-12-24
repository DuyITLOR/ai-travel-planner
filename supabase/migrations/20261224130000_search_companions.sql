-- F8 Tìm bạn đồng hành theo tên, trong mọi người đang công khai. Contract: docs/contract/companions.md mục 4.6.
-- Chỉ thêm hai hàm trong schema private (không mở qua PostgREST: chỉ api gọi được), không sửa gì đã có.

-- ---------- private.fold_name() ----------
-- Chữ thường, bỏ dấu, `đ` → `d`, mỗi cụm khoảng trắng thành một dấu cách: "Tuấn  Kiệt" và "TUAN KIET" cùng ra
-- "tuan kiet". Kết quả không phụ thuộc locale của database: bỏ dấu trước khi lower(), và khoảng trắng liệt kê đủ
-- White_Space của Unicode (như split_whitespace của Rust), vì `\s` không gồm U+00A0 dưới collation "C".
create function private.fold_name(p_text text)
returns text
language sql
immutable
set search_path = ''
as $$
  select btrim(regexp_replace(
    lower(translate(
      regexp_replace(normalize(p_text, nfd), '[\u0300-\u036f]', '', 'g'),
      'đĐ', 'dd'
    )),
    '[\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+', ' ', 'g'
  ));
$$;

revoke all on function private.fold_name(text) from public;

-- ---------- private.search_companions() ----------
-- security definer vì travel_profiles chỉ cho đọc dòng của mình. Luật nhìn thấy phải giữ đúng như
-- private.companion_candidates() ở *_create_admin.sql:
--   * không trả gì khi người gọi chưa công khai (hay là anon: auth.uid() null);
--   * chỉ trả người công khai, không bị admin ẩn, khác người gọi, không có lượt chặn nào giữa hai người.
-- strpos chứ không phải like: `%` và `_` trong p_query là chữ thường. Không còn từ nào sau khi bỏ dấu thì không
-- trả dòng nào. 21 dòng = 20 người hiện ra, và một dòng để biết còn nữa (`hasMore`).
create function private.search_companions(p_query text)
returns table (
  candidate_id uuid,
  display_name text,
  bio          text,
  avatar_path  text,
  interests    text[],
  pace         text,
  daily_budget text,
  free_times   text[]
)
language sql
stable
security definer
set search_path = ''
as $$
  with folded_query as materialized (
    select private.fold_name(p_query) as folded
  ),
  query as materialized (
    select folded, array(select distinct unnest(string_to_array(folded, ' '))) as words
    from folded_query
  )
  select p.id, p.display_name, p.bio, p.avatar_path,
         t.interests, t.pace, t.daily_budget, t.free_times
  from query q
  cross join public.travel_profiles t
  join public.profiles p on p.id = t.user_id
  -- offset 0 giữ truy vấn con này nguyên: không có nó, planner chép fold_name() vào từng chỗ dùng n.folded và
  -- chạy lại cho mỗi từ của p_query, nên một cái tên rất dài làm cả lượt tìm mất nhiều giây.
  -- btrim trước fold_name: check của profiles chỉ giới hạn 40 ký tự sau btrim, nên tên lưu có thể kèm hàng MB
  -- dấu cách ở hai đầu.
  cross join lateral (select private.fold_name(btrim(p.display_name)) as folded offset 0) n
  where q.folded <> ''
    and t.is_public
    and not p.hidden_from_companions
    and t.user_id <> (select auth.uid())
    and exists (
      select 1 from public.travel_profiles me
      where me.user_id = (select auth.uid()) and me.is_public
    )
    and not private.blocked_between((select auth.uid()), t.user_id)
    and not exists (
      select 1 from unnest(q.words) as word
      where strpos(n.folded, word) = 0
    )
  order by starts_with(n.folded, q.folded) desc, n.folded collate "C", t.user_id
  limit 21;
$$;

revoke all on function private.search_companions(text) from public;
grant execute on function private.search_companions(text) to authenticated;
