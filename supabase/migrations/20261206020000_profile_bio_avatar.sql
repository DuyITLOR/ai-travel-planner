-- Hồ sơ công khai: thêm giới thiệu ngắn và ảnh đại diện (docs/contract/posts.md, mục 3 và 4.9).
-- api Rust sửa qua PATCH /me dưới vai trò `authenticated` của người gọi, nên RLS và quyền cột
-- dưới đây là lớp chặn cuối.

alter table public.profiles
  add column bio text
    check (bio is null or (char_length(bio) between 1 and 160 and bio = btrim(bio))),
  -- Đường dẫn trong bucket avatars: "<id người dùng>/<tên file>", luôn trong thư mục của chính mình.
  add column avatar_path text
    check (avatar_path is null or avatar_path ~ '^[0-9a-f-]{36}/[A-Za-z0-9._-]{1,100}$'),
  add constraint profiles_avatar_in_own_folder
    check (avatar_path is null or split_part(avatar_path, '/', 1) = id::text);

-- Người dùng sửa được tên, giới thiệu và ảnh của mình; cờ doanh nghiệp vẫn không sửa được.
revoke update on public.profiles from anon, authenticated;
grant update (display_name, bio, avatar_path) on public.profiles to authenticated;

-- ---------- ảnh đại diện ----------
-- Bucket public: ai cũng xem được qua URL; chỉ chủ ghi/sửa/xoá trong thư mục "<user id>/".
-- Web thu ảnh về 256 px trước khi tải lên, nên 2 MB là dư.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('avatars', 'avatars', true, 2097152,
        array['image/jpeg', 'image/png', 'image/webp'])
on conflict (id) do nothing;

create policy "users upload avatars to their folder" on storage.objects
  for insert to authenticated
  with check (
    bucket_id = 'avatars'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
-- Xoá qua Storage API cần cả quyền đọc object.
create policy "users read their own avatar rows" on storage.objects
  for select to authenticated
  using (
    bucket_id = 'avatars'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
create policy "users delete their own avatars" on storage.objects
  for delete to authenticated
  using (
    bucket_id = 'avatars'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
