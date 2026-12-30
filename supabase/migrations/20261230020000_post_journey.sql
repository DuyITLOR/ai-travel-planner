-- Bài đăng kèm hành trình chia sẻ từ sổ địa điểm (docs/contract/posts.md mục 3, 4.2).
-- Chỉ lưu id địa điểm theo thứ tự đi: ngày giờ và ghi chú check-in là riêng tư, không chép sang bài.
-- Cột mới có giá trị mặc định nên api bản cũ vẫn chạy; áp migration này TRƯỚC khi deploy api bản mới.

-- Rỗng (không kèm hành trình), hoặc 2–200 id dạng "p001", không null, không trùng.
create function private.post_journey_ok(ids text[])
returns boolean
language sql
immutable
set search_path = ''
as $$
  select cardinality(ids) = 0
    or (
      cardinality(ids) between 2 and 200
      and (
        select bool_and(i is not null and i ~ '^p[0-9]{3}$') and count(i) = count(distinct i)
        from unnest(ids) as i
      )
    );
$$;

alter table public.posts
  add column journey_place_ids text[] not null default '{}'
    check (private.post_journey_ok(journey_place_ids));

-- Như *_post_image_paths.sql, thêm: mọi nơi trong hành trình phải là nơi người đăng đã check-in.
drop policy "users create their own posts" on public.posts;
create policy "users create their own posts" on public.posts
  for insert to authenticated
  with check (
    (select auth.uid()) = author_id
    and not exists (
      select 1 from unnest(image_paths) as p
      where split_part(p, '/', 1) <> (select auth.uid())::text
    )
    and not exists (
      select 1 from unnest(journey_place_ids) as j
      where not exists (
        select 1 from public.place_visits v
        where v.user_id = (select auth.uid()) and v.place_id = j
      )
    )
    and (kind = 'moment' or (select private.is_verified_business()))
  );

-- Quyền theo cột (*_restrict_post_insert_columns.sql, *_create_admin.sql): cột mới mặc định không
-- đọc hay ghi được.
grant insert (journey_place_ids) on public.posts to authenticated;
grant select (journey_place_ids) on public.posts to anon, authenticated;
