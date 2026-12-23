export const SIGN_IN_PATH = '/sign-in';
export const SIGN_UP_PATH = '/sign-up';
export const AUTH_CALLBACK_PATH = '/auth/callback';
export const DEFAULT_AFTER_SIGN_IN = '/';
/** Trang sửa hồ sơ du lịch (F1). Nằm dưới `/profile`, tiền tố cần đăng nhập. */
export const TRAVEL_PROFILE_PATH = '/profile/travel';
/** Nhóm đi chơi (F4): danh sách, một trip, và link mời `/trips/join/<token>`. */
export const TRIPS_PATH = '/trips';
export function tripPath(tripId: string): string {
  return `${TRIPS_PATH}/${encodeURIComponent(tripId)}`;
}
/** Sổ địa điểm (F3), cần đăng nhập. */
export const NOTEBOOK_PATH = '/notebook';
/** Tìm bạn đồng hành (F8), cần đăng nhập. */
export const COMPANIONS_PATH = '/companions';
/** Nhắn tin 1-1 (F8): danh sách cuộc trò chuyện và `/messages/<userId>`, cần đăng nhập. */
export const MESSAGES_PATH = '/messages';
export function messagePath(userId: string): string {
  return `${MESSAGES_PATH}/${encodeURIComponent(userId)}`;
}
/** Lịch trình: form tạo lịch (chat với Agent ở `CHAT_PATH` là lối phụ của nó), cần đăng nhập. */
export const ITINERARY_PATH = '/itinerary';
/** Quản trị (F9): chỉ admin; người khác thấy 404 (layout của `/admin`). */
export const ADMIN_PATH = '/admin';
export const ADMIN_POSTS_PATH = `${ADMIN_PATH}/posts`;
export const ADMIN_BUSINESSES_PATH = `${ADMIN_PATH}/businesses`;
export const ADMIN_REPORTS_PATH = `${ADMIN_PATH}/reports`;
/** Nhật ký Agent: cuộc chat Agent của mọi người và trace từng lượt (admin.md 5.13, 5.14). */
export const ADMIN_AGENT_PATH = `${ADMIN_PATH}/agent`;
export function adminAgentConversationPath(conversationId: string): string {
  return `${ADMIN_AGENT_PATH}/${encodeURIComponent(conversationId)}`;
}
/** Chỉ số các lượt Agent, SLO và lịch sử alert (admin.md 5.15, 5.16). */
export const ADMIN_METRICS_PATH = `${ADMIN_PATH}/metrics`;
/** Phiên lập lịch: thời gian từ lúc mở yêu cầu tới lúc lưu, theo cách lập (admin.md 5.17). */
export const ADMIN_SESSIONS_PATH = `${ADMIN_PATH}/sessions`;
/** Dòng log của api, tìm theo một id (admin.md 5.18). */
export const ADMIN_LOGS_PATH = `${ADMIN_PATH}/logs`;
export function adminLogsPath(id: string): string {
  return `${ADMIN_LOGS_PATH}?id=${encodeURIComponent(id)}`;
}
/** Báo cáo địa điểm: cùng trang, chọn bằng query. */
export const ADMIN_PLACE_REPORTS_HREF = `${ADMIN_REPORTS_PATH}?kind=places`;
/** Khám phá địa điểm, khách xem được. */
export const EXPLORE_PATH = '/explore';

/** Route cần đăng nhập. Thêm tiền tố khi làm trang mới (lịch trình, nhóm, sổ địa điểm...). */
export const PROTECTED_PREFIXES = [
  '/trips',
  ITINERARY_PATH,
  '/groups',
  NOTEBOOK_PATH,
  COMPANIONS_PATH,
  MESSAGES_PATH,
  '/profile',
  ADMIN_PATH,
] as const;

export function isProtectedPath(pathname: string): boolean {
  return PROTECTED_PREFIXES.some((p) => pathname === p || pathname.startsWith(`${p}/`));
}

/** Trang đăng nhập/đăng ký: đã đăng nhập thì không cần vào nữa. */
export function isAuthPage(pathname: string): boolean {
  return pathname === SIGN_IN_PATH || pathname === SIGN_UP_PATH;
}

/**
 * Chỉ cho phép quay về đường dẫn nội bộ sau khi đăng nhập, chặn open redirect
 * (`//evil.com`, `https://evil.com`, `/\evil.com`).
 */
export function safeNextPath(next: unknown): string {
  if (typeof next !== 'string' || next.length === 0) return DEFAULT_AFTER_SIGN_IN;
  if (!next.startsWith('/') || next.startsWith('//') || next.startsWith('/\\')) {
    return DEFAULT_AFTER_SIGN_IN;
  }
  // Ký tự điều khiển (xuống dòng, tab...) có thể làm trình duyệt hiểu sai URL.
  if ([...next].some((ch) => ch.charCodeAt(0) < 0x20)) return DEFAULT_AFTER_SIGN_IN;
  if (isAuthPage(next.split(/[?#]/)[0] ?? '')) return DEFAULT_AFTER_SIGN_IN;
  return next;
}
