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
