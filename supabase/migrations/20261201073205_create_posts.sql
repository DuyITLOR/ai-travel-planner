-- F7 Bài đăng: hồ sơ công khai tối thiểu, bài đăng (khoảnh khắc / quảng bá), like, bình luận,
-- và bucket ảnh. Web đọc/ghi thẳng qua Supabase; mọi quyền nằm ở RLS dưới đây.

create schema if not exists private;

-- ---------- profiles ----------
-- Tên hiển thị công khai. Không lưu email ở đây để bảng đọc công khai không lộ email.
create table public.profiles (
  id                   uuid primary key references auth.users (id) on delete cascade,
  display_name         text not null check (char_length(btrim(display_name)) between 1 and 40),
  -- Doanh nghiệp đã duyệt mới được đăng bài quảng bá. Chỉ admin đổi (F9); tạm đặt bằng SQL.
  is_verified_business boolean not null default false,
  created_at           timestamptz not null default now()
);

alter table public.profiles enable row level security;

create policy "profiles are public" on public.profiles
  for select to anon, authenticated using (true);
create policy "users update their own profile" on public.profiles
  for update to authenticated
  using ((select auth.uid()) = id)
  with check ((select auth.uid()) = id);

-- Người dùng chỉ được sửa tên; cờ doanh nghiệp không sửa được qua API.
revoke update on public.profiles from anon, authenticated;
grant update (display_name) on public.profiles to authenticated;

-- Tạo hồ sơ khi đăng ký: lấy tên Google nếu có, không thì "Thành viên".
create function private.handle_new_user()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  insert into public.profiles (id, display_name)
  values (
    new.id,
    coalesce(
      nullif(left(btrim(new.raw_user_meta_data ->> 'full_name'), 40), ''),
      nullif(left(btrim(new.raw_user_meta_data ->> 'name'), 40), ''),
      'Thành viên'
    )
  )
  on conflict (id) do nothing;
  return new;
end;
$$;

create trigger on_auth_user_created
  after insert on auth.users
  for each row execute function private.handle_new_user();

-- Người dùng đã có trước migration này.
insert into public.profiles (id, display_name)
select
  u.id,
  coalesce(
    nullif(left(btrim(u.raw_user_meta_data ->> 'full_name'), 40), ''),
    nullif(left(btrim(u.raw_user_meta_data ->> 'name'), 40), ''),
    'Thành viên'
  )
from auth.users u
on conflict (id) do nothing;

create function private.is_verified_business()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce(
    (select p.is_verified_business from public.profiles p where p.id = (select auth.uid())),
    false
  );
$$;

revoke all on function private.is_verified_business() from public;
grant usage on schema private to authenticated;
grant execute on function private.is_verified_business() to authenticated;

-- ---------- posts ----------
create table public.posts (
  id         uuid primary key default gen_random_uuid(),
  author_id  uuid not null references public.profiles (id) on delete cascade,
  kind       text not null default 'moment' check (kind in ('moment', 'promo')),
  body       text not null check (char_length(btrim(body)) between 1 and 2000),
  place_id   text references public.places (id) on delete set null,
  -- Đường dẫn trong bucket post-images: "<author_id>/<tên file>".
  image_path text check (image_path is null or image_path ~ '^[0-9a-f-]{36}/[A-Za-z0-9._-]{1,100}$'),
  created_at timestamptz not null default now()
);

create index posts_created_at_idx on public.posts (created_at desc);
create index posts_author_id_idx on public.posts (author_id);
create index posts_place_id_idx on public.posts (place_id);

alter table public.posts enable row level security;

create policy "posts are public" on public.posts
  for select to anon, authenticated using (true);
create policy "users create their own posts" on public.posts
  for insert to authenticated
  with check (
    (select auth.uid()) = author_id
    and (image_path is null or split_part(image_path, '/', 1) = (select auth.uid())::text)
    and (kind = 'moment' or (select private.is_verified_business()))
  );
create policy "users delete their own posts" on public.posts
  for delete to authenticated
  using ((select auth.uid()) = author_id);

-- ---------- likes ----------
create table public.post_likes (
  post_id    uuid not null references public.posts (id) on delete cascade,
  user_id    uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (post_id, user_id)
);

create index post_likes_user_id_idx on public.post_likes (user_id);

alter table public.post_likes enable row level security;

create policy "likes are public" on public.post_likes
  for select to anon, authenticated using (true);
create policy "users like as themselves" on public.post_likes
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users remove their own likes" on public.post_likes
  for delete to authenticated
  using ((select auth.uid()) = user_id);

-- ---------- comments ----------
create table public.post_comments (
  id         uuid primary key default gen_random_uuid(),
  post_id    uuid not null references public.posts (id) on delete cascade,
  author_id  uuid not null references public.profiles (id) on delete cascade,
  body       text not null check (char_length(btrim(body)) between 1 and 500),
  created_at timestamptz not null default now()
);

create index post_comments_post_id_created_at_idx on public.post_comments (post_id, created_at);
create index post_comments_author_id_idx on public.post_comments (author_id);

alter table public.post_comments enable row level security;

create policy "comments are public" on public.post_comments
  for select to anon, authenticated using (true);
create policy "users comment as themselves" on public.post_comments
  for insert to authenticated
  with check ((select auth.uid()) = author_id);
create policy "users delete their own comments" on public.post_comments
  for delete to authenticated
  using ((select auth.uid()) = author_id);

-- ---------- ảnh ----------
-- Bucket public: ai cũng xem được ảnh qua URL; chỉ chủ ghi/xoá trong thư mục "<user id>/".
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('post-images', 'post-images', true, 5242880,
        array['image/jpeg', 'image/png', 'image/webp'])
on conflict (id) do nothing;

create policy "users upload post images to their folder" on storage.objects
  for insert to authenticated
  with check (
    bucket_id = 'post-images'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
-- Xoá qua Storage API cần cả quyền đọc object.
create policy "users read their own post image rows" on storage.objects
  for select to authenticated
  using (
    bucket_id = 'post-images'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
create policy "users delete their own post images" on storage.objects
  for delete to authenticated
  using (
    bucket_id = 'post-images'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
