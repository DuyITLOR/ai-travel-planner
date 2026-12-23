-- F8 Tìm bạn đồng hành theo tên, trong mọi người đang công khai. Contract: docs/contract/companions.md mục 4.6.
-- Chỉ thêm hai hàm trong schema private (không mở qua PostgREST: chỉ api gọi được), không sửa gì đã có.

-- ---------- private.fold_name() ----------
-- Chữ thường, bỏ dấu, `đ` → `d`: "Tuấn Kiệt" và "TUAN KIET" cùng ra "tuan kiet". Bỏ dấu trước khi lower() để kết
-- quả không phụ thuộc locale của database.
create function private.fold_name(p_text text)
returns text
language sql
immutable
set search_path = ''
as $$
  select lower(translate(
    regexp_replace(normalize(p_text, nfd), '[\u0300-\u036f]', '', 'g'),
    'đĐ', 'dd'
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
  with query as (
    select btrim(regexp_replace(private.fold_name(p_query), '\s+', ' ', 'g')) as folded
  )
  select p.id, p.display_name, p.bio, p.avatar_path,
         t.interests, t.pace, t.daily_budget, t.free_times
  from query q
  cross join public.travel_profiles t
  join public.profiles p on p.id = t.user_id
  cross join lateral (select private.fold_name(p.display_name) as folded) n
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
      select 1 from unnest(string_to_array(q.folded, ' ')) as word
      where strpos(n.folded, word) = 0
    )
  order by starts_with(n.folded, q.folded) desc, n.folded collate "C", t.user_id
  limit 21;
$$;

revoke all on function private.search_companions(text) from public;
grant execute on function private.search_companions(text) to authenticated;
