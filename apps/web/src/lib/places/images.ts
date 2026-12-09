/** Bucket public chứa ảnh địa điểm; tên object trùng tên file trong `data/images/`. */
export const PLACE_IMAGE_BUCKET = 'place-images';

// `images[].file` trong bảng places có dạng `images/p001_1.jpg`.
const FILE = /^images\/(p\d{3}_\d{1,2}\.jpg)$/;

/** URL public của một ảnh địa điểm, hoặc null khi đường dẫn không đúng dạng hay thiếu Supabase URL. */
export function placeImageUrl(supabaseUrl: string, file: string | null | undefined): string | null {
  const name = file ? FILE.exec(file)?.[1] : undefined;
  if (!name || !supabaseUrl) return null;
  return `${supabaseUrl.replace(/\/+$/, '')}/storage/v1/object/public/${PLACE_IMAGE_BUCKET}/${name}`;
}
