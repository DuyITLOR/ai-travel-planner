/**
 * Ai vào được khu quản trị và ai đổi được gì (docs/contract/admin.md, giới thiệu và mục 5): admin
 * (`isAdmin`) đọc và ghi mọi thứ; observer (`isObserver`, không admin) đọc mọi trang (mọi `GET /admin/*`)
 * nhưng không duyệt, ẩn hay đổi gì (mọi endpoint ghi trả `403 not-admin`). Người khác không vào được.
 */
export type AdminAccess = 'admin' | 'observer';

export function adminAccess(
  me: { isAdmin: boolean; isObserver?: boolean } | null | undefined,
): AdminAccess | null {
  if (me?.isAdmin) return 'admin';
  if (me?.isObserver) return 'observer';
  return null;
}

/** Chỉ admin thấy nút duyệt, từ chối, xử lý, ẩn, bỏ ẩn, thu hồi. */
export function canChange(access: AdminAccess | null): boolean {
  return access === 'admin';
}

/** Dòng thay cho các nút thao tác khi người xem là observer. */
export const READ_ONLY_NOTE = 'Chỉ xem (observer): không duyệt hay đổi được gì.';
