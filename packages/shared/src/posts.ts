import { z } from 'zod';

// Khớp ràng buộc của supabase/migrations/*_create_posts.sql để báo lỗi trước khi gọi database.

export const POST_BODY_MAX = 2000;
export const COMMENT_BODY_MAX = 500;
/** Số ảnh tối đa của một bài (docs/contract/posts.md, mục 4.2). */
export const POST_IMAGES_MAX = 4;
/** Độ dài tối đa của phần giới thiệu trên hồ sơ (mục 4.9). */
export const BIO_MAX = 160;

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

/** Số nơi của một hành trình chia sẻ (mục 4.2). */
export const JOURNEY_MIN = 2;
export const JOURNEY_MAX = 200;

/** Form chia sẻ hành trình từ sổ địa điểm: bài khoảnh khắc kèm `journeyPlaceIds` theo thứ tự đi. */
export const JourneyShareInput = PostInput.pick({ body: true }).extend({
  journeyPlaceIds: z
    .array(z.string().regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.'))
    .min(JOURNEY_MIN, `Chọn ít nhất ${JOURNEY_MIN} nơi để chia sẻ.`)
    .max(JOURNEY_MAX, `Một hành trình có tối đa ${JOURNEY_MAX} nơi.`)
    .refine((ids) => new Set(ids).size === ids.length, 'Có địa điểm bị trùng.'),
});
export type JourneyShareInput = z.infer<typeof JourneyShareInput>;

/** Body của `PATCH /me` mà web gửi (mục 4.9). Tên luôn gửi; bio rỗng gửi `null`. */
export const ProfileUpdateInput = z.object({
  displayName: text(40, 'Tên hiển thị đang trống.', 'Tên hiển thị tối đa 40 ký tự.'),
  bio: z
    .string()
    .trim()
    .max(BIO_MAX, `Giới thiệu tối đa ${BIO_MAX} ký tự.`)
    .nullable()
    .transform((v) => (v ? v : null)),
});
export type ProfileUpdateInput = z.infer<typeof ProfileUpdateInput>;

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

// Trường mới (avatarPath, bio, imagePaths) có giá trị mặc định: api bản trước chưa gửi chúng, và web
// với api không deploy cùng lúc (contract mục 5).

export const PostAuthor = z.object({
  id: z.string().uuid(),
  displayName: z.string(),
  /** Đường dẫn trong bucket `avatars`. */
  avatarPath: z.string().nullable().default(null),
  isVerifiedBusiness: z.boolean(),
});
export type PostAuthor = z.infer<typeof PostAuthor>;

/**
 * `GET /me`, `PATCH /me`: tác giả cộng phần giới thiệu, cờ admin và cờ observer (chỉ đọc các trang
 * quan sát, docs/contract/admin.md 5.13–5.18). Thiếu `isObserver` (api bản trước) là `false` (posts.md mục 3).
 */
export const Profile = PostAuthor.extend({
  bio: z.string().nullable().default(null),
  isAdmin: z.boolean().default(false),
  isObserver: z.boolean().default(false),
});
export type Profile = z.infer<typeof Profile>;

export const PostComment = z.object({
  id: z.string().uuid(),
  postId: z.string().uuid(),
  body: z.string(),
  createdAt: z.string(),
  author: PostAuthor,
});
export type PostComment = z.infer<typeof PostComment>;

/** `imagePaths` mới; api bản trước chỉ có `imagePath` (một ảnh). Web chỉ dùng `imagePaths`. */
export const withImagePaths = <T extends { imagePaths?: string[]; imagePath?: string | null }>(
  v: T,
) => {
  const { imagePath, imagePaths, ...rest } = v;
  return { ...rest, imagePaths: imagePaths ?? (imagePath ? [imagePath] : []) };
};

const imageFields = {
  imagePaths: z.array(z.string()).max(POST_IMAGES_MAX).optional(),
  imagePath: z.string().nullable().optional(),
};

/** Trạng thái duyệt (mục 3): bài quảng bá chờ admin duyệt; bài khoảnh khắc luôn `approved`. */
export const POST_STATUSES = ['pending', 'approved', 'rejected'] as const;
export type PostStatus = (typeof POST_STATUSES)[number];

/** Hành trình tác giả chia sẻ: chỉ có địa điểm, không có ngày giờ check-in (mục 3). */
export const Journey = z.object({
  stops: z
    .array(
      z.object({
        id: z.string(),
        name: z.string(),
        district: z.string(),
        lat: z.number(),
        lon: z.number(),
      }),
    )
    .min(JOURNEY_MIN),
});
export type Journey = z.infer<typeof Journey>;

/** Post trước khi gộp ảnh; `AdminPost` (admin.ts) mở rộng từ đây. */
export const PostObject = z.object({
  id: z.string().uuid(),
  kind: z.enum(['moment', 'promo']),
  // api trước F9 chưa gửi: mọi bài khi đó đều đang hiện.
  status: z.enum(POST_STATUSES).default('approved'),
  /** Lý do admin từ chối; chỉ tác giả thấy, chỉ khi `rejected`. */
  reviewNote: z.string().nullable().default(null),
  body: z.string(),
  ...imageFields,
  createdAt: z.string(),
  author: PostAuthor,
  place: z.object({ id: z.string(), name: z.string() }).nullable(),
  // api bản trước chưa gửi.
  journey: Journey.nullable().default(null),
  likeCount: z.number().int().nonnegative(),
  likedByMe: z.boolean(),
  comments: z.array(PostComment),
});

export const Post = PostObject.transform(withImagePaths);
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
export const DeletedPost = z.object(imageFields).transform(withImagePaths);
export type DeletedPost = z.infer<typeof DeletedPost>;
