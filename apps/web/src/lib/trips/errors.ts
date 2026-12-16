import { ApiProblem } from '@/lib/api';

/** Câu tiếng Việt theo slug của problem type; slug lạ theo status (contract mục 5). */
export function tripErrorMessage(e: unknown): string {
  if (!(e instanceof ApiProblem)) return 'Không kết nối được máy chủ. Thử lại sau.';
  switch (e.slug) {
    case 'unauthenticated':
      return 'Phiên đăng nhập đã hết. Đăng nhập lại rồi thử lại.';
    case 'not-trip-owner':
      return 'Chỉ người tạo nhóm mới làm được việc này.';
    case 'not-own-cap':
      return 'Bạn chỉ đặt được mức chi của chính mình.';
    case 'trip-not-found':
      return 'Không tìm thấy nhóm này, hoặc bạn không còn trong nhóm.';
    case 'profile-not-found':
      return 'Tài khoản chưa có hồ sơ người dùng. Đăng xuất rồi đăng nhập lại.';
    case 'invite-not-found':
      return 'Link mời không đúng hoặc đã được thay bằng link mới. Xin người tạo nhóm link mới.';
    case 'invite-expired':
      return 'Link mời đã hết hạn (7 ngày). Xin người tạo nhóm link mới.';
    case 'trip-full':
      return 'Nhóm đã đủ 8 người.';
    case 'member-not-found':
      return 'Người này không còn trong nhóm. Tải lại trang để xem danh sách mới.';
    case 'owner-cannot-leave':
      return 'Người tạo nhóm chưa rời được. Chuyển quyền cho một thành viên, hoặc xoá nhóm.';
    case 'validation':
      return 'Thông tin không hợp lệ. Kiểm tra lại rồi thử lại.';
    case 'database-unavailable':
      return 'Máy chủ dữ liệu đang bận. Thử lại sau ít phút.';
  }
  return e.status < 500 && e.detail ? e.detail : 'Có lỗi ở máy chủ. Thử lại sau.';
}
