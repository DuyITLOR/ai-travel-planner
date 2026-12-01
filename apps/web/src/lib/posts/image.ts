/** Khớp cấu hình bucket `post-images` trong migration create_posts. */
export const POST_IMAGE_BUCKET = 'post-images';
export const POST_IMAGE_MAX_BYTES = 5 * 1024 * 1024;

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

/** URL công khai của ảnh trong bucket public. */
export function postImageUrl(supabaseUrl: string, path: string): string {
  const encoded = path.split('/').map(encodeURIComponent).join('/');
  return `${supabaseUrl}/storage/v1/object/public/${POST_IMAGE_BUCKET}/${encoded}`;
}
