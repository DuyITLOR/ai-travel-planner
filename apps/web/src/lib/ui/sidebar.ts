/**
 * Thanh bên thu gọn hay mở, nhớ bằng cookie để server render đúng trạng thái ngay lần đầu
 * (không nháy). Chỉ là tuỳ chọn giao diện, không chứa gì nhạy cảm.
 */
export const SIDEBAR_COOKIE = 'atp-sidebar';

export type SidebarState = 'expanded' | 'collapsed';

/** Giá trị cookie lạ hoặc thiếu thì coi như đang mở. */
export function parseSidebarState(value: string | undefined): SidebarState {
  return value === 'collapsed' ? 'collapsed' : 'expanded';
}
