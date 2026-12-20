/** Trạng thái gợi ý của trang (docs/contract/companions.md mục 4.2 `state`). */
export type CompanionsState = 'needs-travel-profile' | 'not-public' | 'ok';

/**
 * Trạng thái cần hiện khi công tắc đang ở `shownPublic`: tắt là ẩn gợi ý ngay, không chờ trang tải
 * lại (lúc tắt trang không tải lại). Bật thì giữ `state` của trang cho tới khi gợi ý mới về.
 */
export function visibleState(state: CompanionsState, shownPublic: boolean): CompanionsState {
  if (state === 'needs-travel-profile') return state;
  return shownPublic ? state : 'not-public';
}

/** Công khai hay không: giá trị vừa lưu trong lần mở trang này, chưa lưu thì theo trang. */
export function currentPublic(pagePublic: boolean, saved: boolean | undefined): boolean {
  return saved ?? pagePublic;
}
