import { ApiProblem } from '@/lib/api';
import { ReplyTimeout } from '@/lib/agent/reply';

/** Một lượt hỏng, thành câu cho người dùng. `signIn`: phiên hết hạn, cần đăng nhập lại. */
export type Failure = { text: string; signIn: boolean };

/** Rẽ nhánh theo slug của problem, không theo `title` hay `detail` (docs/contract/agent.md 4.3). */
export function describeFailure(e: unknown): Failure {
  if (e instanceof ReplyTimeout)
    return { text: 'Agent chưa trả lời kịp. Thử lại nhé.', signIn: false };
  if (!(e instanceof ApiProblem)) {
    return { text: 'Không kết nối được tới máy chủ. Thử lại sau.', signIn: false };
  }
  if (e.slug === 'unauthenticated' || e.status === 401) {
    return { text: 'Phiên đăng nhập đã hết hạn.', signIn: true };
  }
  if (e.slug === 'agent-unavailable') {
    return { text: 'Agent đang tạm nghỉ. Thử lại sau ít phút.', signIn: false };
  }
  if (e.slug === 'agent-failed')
    return { text: 'Agent chưa trả lời được. Thử lại nhé.', signIn: false };
  if (e.slug === 'turn-in-progress') {
    // Mục 2 bước 6a: lượt trước của cuộc chưa xong; tin này chưa được lưu.
    return {
      text: 'Agent vẫn đang trả lời tin trước của cuộc này. Đợi tin đó tới rồi thử lại nhé.',
      signIn: false,
    };
  }
  if (e.slug === 'plan-rejected') {
    return { text: 'Lịch còn vi phạm luật nên chưa lưu được. Xem các dòng đỏ.', signIn: false };
  }
  if (e.slug === 'itinerary-not-found') {
    return { text: 'Không còn lịch này. Có thể nó đã bị xoá.', signIn: false };
  }
  if (e.slug === 'profile-not-found') {
    return { text: 'Tài khoản chưa có hồ sơ. Đăng xuất rồi đăng nhập lại.', signIn: false };
  }
  if (e.slug === 'database-unavailable') {
    return { text: 'Máy chủ dữ liệu đang bận. Thử lại sau giây lát.', signIn: false };
  }
  if (e.slug === 'validation') {
    return { text: 'Yêu cầu chưa hợp lệ. Kiểm tra lại các ô rồi thử lại.', signIn: false };
  }
  if (e.status >= 400 && e.status < 500) {
    return { text: e.detail || 'Yêu cầu không hợp lệ.', signIn: false };
  }
  return { text: 'Máy chủ đang bận. Thử lại sau giây lát.', signIn: false };
}

/** Tin `error` của một lượt (4.1, 4.2): xử như problem cùng `type` và `status`. */
export function describeTurnError(type: string, status: number, text: string): Failure {
  return describeFailure(new ApiProblem(status, type, [], text));
}
