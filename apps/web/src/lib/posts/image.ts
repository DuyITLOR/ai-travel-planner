import { POST_IMAGES_MAX } from '@atp/shared';

/** Khớp cấu hình bucket `post-images` trong migration create_posts. */
export const POST_IMAGE_BUCKET = 'post-images';
export const POST_IMAGE_MAX_BYTES = 5 * 1024 * 1024;
/** Bucket ảnh đại diện (migration profile_bio_avatar). */
export const AVATAR_BUCKET = 'avatars';
export { POST_IMAGES_MAX };

const EXT_BY_TYPE: Record<string, string> = {
  'image/jpeg': 'jpg',
  'image/png': 'png',
  'image/webp': 'webp',
};

export type ImageCheck = { ok: true; ext: string } | { ok: false; error: string };

/** Kiểm tra ảnh trước khi tải lên; bucket cũng chặn lại lần nữa. */
export function checkPostImage(file: { type: string; size: number }): ImageCheck {
  const ext = EXT_BY_TYPE[file.type];
  if (!ext) return { ok: false, error: 'Chỉ nhận ảnh JPG, PNG hoặc WebP.' };
  if (file.size > POST_IMAGE_MAX_BYTES) return { ok: false, error: 'Ảnh tối đa 5 MB.' };
  return { ok: true, ext };
}

const UUID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
const UUID_RE = new RegExp(`^${UUID}$`, 'i');
const OWN_IMAGE_RE = new RegExp(`^(${UUID})/${UUID}\\.(jpg|png|webp)$`);

export function isUuid(value: string): boolean {
  return UUID_RE.test(value);
}

/** Đường dẫn ảnh mới trong thư mục của người dùng: "<user id>/<uuid>.<ext>". */
export function newImagePath(userId: string, ext: string): string {
  return `${userId}/${crypto.randomUUID()}.${ext}`;
}

/** Đúng dạng newImagePath và nằm trong thư mục của chính người dùng này. */
export function isOwnImagePath(userId: string, path: string): boolean {
  const m = OWN_IMAGE_RE.exec(path);
  return m !== null && m[1] === userId;
}

/**
 * Danh sách đường dẫn ảnh của một bài: tối đa POST_IMAGES_MAX, không trùng, đều trong thư mục
 * của người dùng này. `null` khi có cái sai.
 */
export function ownImagePaths(userId: string, paths: string[]): string[] | null {
  if (paths.length > POST_IMAGES_MAX || new Set(paths).size !== paths.length) return null;
  return paths.every((p) => isOwnImagePath(userId, p)) ? paths : null;
}

function publicUrl(supabaseUrl: string, bucket: string, path: string): string {
  const encoded = path.split('/').map(encodeURIComponent).join('/');
  return `${supabaseUrl}/storage/v1/object/public/${bucket}/${encoded}`;
}

/** URL công khai của ảnh bài đăng trong bucket public. */
export function postImageUrl(supabaseUrl: string, path: string): string {
  return publicUrl(supabaseUrl, POST_IMAGE_BUCKET, path);
}

/** URL công khai của ảnh đại diện; `null` khi chưa có ảnh hoặc chưa cấu hình Supabase. */
export function avatarUrl(supabaseUrl: string, path: string | null): string | null {
  return path && supabaseUrl ? publicUrl(supabaseUrl, AVATAR_BUCKET, path) : null;
}
