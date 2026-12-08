import { publicUrl } from '@/lib/supabase/storage';
import type { PlaceImage } from './types';

/** Bucket public chứa ảnh địa điểm (tạo trên Supabase Dashboard). */
export const PLACE_IMAGE_BUCKET = 'place-images';

/**
 * Đường dẫn trong bucket của một ảnh: `images[].file` của bảng `places` bỏ tiền tố thư mục
 * `images/` của bộ dữ liệu (data/images/p001_1.jpg → p001_1.jpg).
 */
export function placeImagePath(file: string): string {
  return file.replace(/^images\//, '');
}

/**
 * Ảnh được phép hiện công khai. Ảnh ghi giấy phép "chưa rõ…" (lấy từ trang chính thức, chưa xin
 * phép, xem data/README.md) không được tải lên bucket nên bỏ qua.
 */
export function isPublishable(image: Pick<PlaceImage, 'license'>): boolean {
  return !image.license.trim().toLowerCase().startsWith('chưa rõ');
}

/** Các ảnh hiện được của một địa điểm, giữ thứ tự trong cột `images`. */
export function publishableImages<I extends Pick<PlaceImage, 'license'>>(images: I[]): I[] {
  return images.filter(isPublishable);
}

/** URL công khai của ảnh địa điểm; `null` khi chưa cấu hình Supabase. */
export function placeImageUrl(supabaseUrl: string, image: Pick<PlaceImage, 'file'>): string | null {
  return supabaseUrl
    ? publicUrl(supabaseUrl, PLACE_IMAGE_BUCKET, placeImagePath(image.file))
    : null;
}
