-- Bài đăng có tối đa 4 ảnh (docs/contract/posts.md, mục 4.2): thêm cột image_paths (mảng).
-- Database dùng chung giữa các bản api, nên đổi theo hai bước:
--   1. (migration này) thêm image_paths, GIỮ image_path; trigger giữ hai cột khớp nhau, để api bản cũ
--      (chỉ biết image_path) và bản mới (ghi image_paths) chạy cùng lúc được.
--   2. (migration sau, khi mọi bản api đã đọc image_paths) bỏ trigger và cột image_path.

-- Mỗi phần tử đúng dạng "<uuid>/<tên file>", không null, không trùng, tối đa 4 phần tử.
create function private.post_image_paths_ok(paths text[])
returns boolean
language sql
immutable
set search_path = ''
as $$
  select cardinality(paths) <= 4
    and coalesce(bool_and(p is not null and p ~ '^[0-9a-f-]{36}/[A-Za-z0-9._-]{1,100}$'), true)
    and count(p) = count(distinct p)
  from unnest(paths) as p;
$$;

alter table public.posts
  add column image_paths text[] not null default '{}'
    check (private.post_image_paths_ok(image_paths));

update public.posts set image_paths = array[image_path] where image_path is not null;

-- Bài mới từ api bản cũ chỉ có image_path: chép sang image_paths. Bài từ bản mới chỉ có
-- image_paths: image_path là ảnh đầu, để bản cũ vẫn hiện được một ảnh. Chạy trước khi RLS
-- kiểm tra dòng mới, nên policy dưới đây chỉ cần xét image_paths.
create function private.sync_post_image_path()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if cardinality(new.image_paths) = 0 and new.image_path is not null then
    new.image_paths := array[new.image_path];
  elsif cardinality(new.image_paths) > 0 then
    new.image_path := new.image_paths[1];
  end if;
  return new;
end;
$$;

create trigger posts_sync_image_path
  before insert on public.posts
  for each row execute function private.sync_post_image_path();

-- Policy cũ nhắc tới image_path: tạo lại với image_paths. Mọi ảnh phải nằm trong thư mục người đăng.
drop policy "users create their own posts" on public.posts;
create policy "users create their own posts" on public.posts
  for insert to authenticated
  with check (
    (select auth.uid()) = author_id
    and not exists (
      select 1 from unnest(image_paths) as p
      where split_part(p, '/', 1) <> (select auth.uid())::text
    )
    and (kind = 'moment' or (select private.is_verified_business()))
  );

-- Quyền INSERT theo cột (20261201093107): thêm image_paths, giữ image_path cho api bản cũ.
revoke insert on public.posts from anon, authenticated;
grant insert (author_id, kind, body, place_id, image_path, image_paths) on public.posts to authenticated;
