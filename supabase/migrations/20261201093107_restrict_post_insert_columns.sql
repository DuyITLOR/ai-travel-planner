-- Supabase mặc định cấp INSERT mọi cột của bảng public cho anon/authenticated, nên client gọi
-- thẳng PostgREST có thể tự đặt created_at (vd. "9999-01-01" để ghim bài lên đầu bảng tin,
-- đảo thứ tự bình luận) hoặc tự chọn id. Chỉ cấp INSERT cho các cột người dùng được nhập;
-- id và created_at luôn lấy giá trị mặc định của database.

revoke insert on public.posts from anon, authenticated;
grant insert (author_id, kind, body, place_id, image_path) on public.posts to authenticated;

revoke insert on public.post_comments from anon, authenticated;
grant insert (post_id, author_id, body) on public.post_comments to authenticated;

revoke insert on public.post_likes from anon, authenticated;
grant insert (post_id, user_id) on public.post_likes to authenticated;

-- Không có policy UPDATE nên RLS đã chặn sửa; thu hồi luôn quyền ở mức bảng cho rõ ràng.
revoke update on public.posts, public.post_comments, public.post_likes from anon, authenticated;
