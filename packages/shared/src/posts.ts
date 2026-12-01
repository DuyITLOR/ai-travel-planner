import { z } from 'zod';

// Khớp ràng buộc của supabase/migrations/*_create_posts.sql để báo lỗi trước khi gọi database.

export const POST_BODY_MAX = 2000;
export const COMMENT_BODY_MAX = 500;

const text = (max: number, empty: string, tooLong: string) =>
  z.string().trim().min(1, empty).max(max, tooLong);

export const PostInput = z.object({
  body: text(
    POST_BODY_MAX,
    'Viết vài chữ cho bài đăng.',
    `Bài đăng tối đa ${POST_BODY_MAX} ký tự.`,
  ),
  kind: z.enum(['moment', 'promo']).default('moment'),
  placeId: z
    .string()
    .regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.')
    .nullable()
    .default(null),
});
export type PostInput = z.infer<typeof PostInput>;

export const CommentInput = z.object({
  postId: z.string().uuid('Bài đăng không hợp lệ.'),
  body: text(
    COMMENT_BODY_MAX,
    'Bình luận đang trống.',
    `Bình luận tối đa ${COMMENT_BODY_MAX} ký tự.`,
  ),
});
export type CommentInput = z.infer<typeof CommentInput>;

// ---------- Response của api: docs/contract/posts.md, mục 3. Khớp tay với apps/api/src/posts/model.rs. ----------

export const PostAuthor = z.object({
  id: z.string().uuid(),
  displayName: z.string(),
  isVerifiedBusiness: z.boolean(),
});
export type PostAuthor = z.infer<typeof PostAuthor>;

/** `GET /me`: cùng ba trường với tác giả. */
export const Profile = PostAuthor;
export type Profile = PostAuthor;

export const PostComment = z.object({
  id: z.string().uuid(),
  postId: z.string().uuid(),
  body: z.string(),
  createdAt: z.string(),
  author: PostAuthor,
});
export type PostComment = z.infer<typeof PostComment>;

export const Post = z.object({
  id: z.string().uuid(),
  kind: z.enum(['moment', 'promo']),
  body: z.string(),
  imagePath: z.string().nullable(),
  createdAt: z.string(),
  author: PostAuthor,
  place: z.object({ id: z.string(), name: z.string() }).nullable(),
  likeCount: z.number().int().nonnegative(),
  likedByMe: z.boolean(),
  comments: z.array(PostComment),
});
export type Post = z.infer<typeof Post>;

export const Feed = z.object({
  posts: z.array(Post),
  nextBefore: z.string().nullable(),
});
export type Feed = z.infer<typeof Feed>;

export const MentionedPlace = z.object({
  id: z.string(),
  name: z.string(),
  category: z.string(),
  district: z.string(),
  count: z.number().int().positive(),
});
export type MentionedPlace = z.infer<typeof MentionedPlace>;

export const MentionedPlaces = z.object({ places: z.array(MentionedPlace) });

/** `DELETE /posts/{postId}`: đường dẫn ảnh để web xoá khỏi Storage. */
export const DeletedPost = z.object({ imagePath: z.string().nullable() });
