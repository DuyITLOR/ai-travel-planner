// Nền bản đồ do trình duyệt tải thẳng, không cần key; đổi nguồn bằng NEXT_PUBLIC_MAP_STYLE_URL.
// Positron: nền xám nhạt, đường mảnh, ít màu, để ghim xanh nổi lên trên.
export const MAP_STYLE_URL =
  process.env.NEXT_PUBLIC_MAP_STYLE_URL || 'https://tiles.openfreemap.org/styles/positron';
/** Nền tối cho "Xem lại hành trình" (sổ địa điểm), cùng nguồn tile. */
export const MAP_DARK_STYLE_URL = 'https://tiles.openfreemap.org/styles/dark';

/** Trung tâm TP.HCM (Quận 1), [lon, lat]. */
export const MAP_CENTER: [number, number] = [106.7009, 10.7769];
export const MAP_ZOOM = 12;
/** Zoom tối đa khi tự khớp khung, để một điểm không bị phóng sát tận mái nhà. */
export const MAP_FIT_MAX_ZOOM = 16;
/** Từ zoom này tên điểm hiện cạnh ghim (mức thấy rõ quận, phường). */
export const LABEL_MIN_ZOOM = 14;
/** Font cho tên điểm khi style không có layer chữ nào (tên font của OpenFreeMap). */
export const LABEL_FONT_FALLBACK = ['Noto Sans Regular'];
