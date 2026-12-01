// Nền bản đồ do trình duyệt tải thẳng, không cần key; đổi nguồn bằng NEXT_PUBLIC_MAP_STYLE_URL.
// Positron: nền xám nhạt, đường mảnh, ít màu, để ghim xanh nổi lên trên.
export const MAP_STYLE_URL =
  process.env.NEXT_PUBLIC_MAP_STYLE_URL || 'https://tiles.openfreemap.org/styles/positron';

/** Trung tâm TP.HCM (Quận 1), [lon, lat]. */
export const MAP_CENTER: [number, number] = [106.7009, 10.7769];
export const MAP_ZOOM = 12;
/** Zoom tối đa khi tự khớp khung, để một điểm không bị phóng sát tận mái nhà. */
export const MAP_FIT_MAX_ZOOM = 16;
/** Từ zoom này trở lên ghim không còn gom nhóm; điểm trùng toạ độ thì mở danh sách khi bấm vòng. */
export const CLUSTER_MAX_ZOOM = 15;
/** Font cho số trên vòng nhóm khi style không có layer chữ nào (tên font của OpenFreeMap). */
export const CLUSTER_FONT_FALLBACK = ['Noto Sans Bold'];
