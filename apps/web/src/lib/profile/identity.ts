import { BIO_MAX, DISPLAY_NAME_MAX } from '@atp/shared';

// Tên, giới thiệu và ảnh đại diện lưu trên server qua `PATCH /me` (docs/contract/posts.md, mục 4.9).
// File này chỉ còn phần xử lý ảnh trên trình duyệt trước khi tải lên bucket `avatars`.

export { BIO_MAX, DISPLAY_NAME_MAX };
/** Cạnh ảnh đại diện sau khi cắt vuông và thu nhỏ (px). */
export const AVATAR_SIZE = 256;
/** Ảnh gốc lớn hơn mức này thì từ chối trước khi đọc. */
export const AVATAR_INPUT_MAX_BYTES = 8 * 1024 * 1024;
/** Khớp `file_size_limit` của bucket avatars. */
const AVATAR_UPLOAD_MAX_BYTES = 2 * 1024 * 1024;

/**
 * Cắt ảnh thành hình vuông ở giữa, thu về AVATAR_SIZE px và nén JPEG. Chạy trên trình duyệt nên
 * ảnh gốc (có thể có vị trí GPS trong EXIF) không rời máy; chỉ bản đã vẽ lại được tải lên.
 * Ném lỗi có câu tiếng Việt để hiện cho người dùng.
 */
export async function fileToAvatar(file: File): Promise<Blob> {
  if (!/^image\/(jpeg|png|webp|gif)$/.test(file.type)) {
    throw new Error('Chỉ nhận ảnh JPG, PNG, WebP hoặc GIF.');
  }
  if (file.size > AVATAR_INPUT_MAX_BYTES) throw new Error('Ảnh lớn quá, chọn ảnh dưới 8 MB.');

  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    throw new Error('Không đọc được ảnh này.');
  }
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement('canvas');
  canvas.width = AVATAR_SIZE;
  canvas.height = AVATAR_SIZE;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Trình duyệt không xử lý được ảnh.');
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, AVATAR_SIZE, AVATAR_SIZE);
  ctx.drawImage(
    bitmap,
    (bitmap.width - side) / 2,
    (bitmap.height - side) / 2,
    side,
    side,
    0,
    0,
    AVATAR_SIZE,
    AVATAR_SIZE,
  );
  bitmap.close();
  const blob = await new Promise<Blob | null>((resolve) =>
    canvas.toBlob(resolve, 'image/jpeg', 0.85),
  );
  if (!blob) throw new Error('Trình duyệt không xử lý được ảnh.');
  if (blob.size > AVATAR_UPLOAD_MAX_BYTES) throw new Error('Ảnh sau khi nén vẫn quá lớn.');
  return blob;
}
