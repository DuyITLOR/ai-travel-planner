'use server';

import {
  type DirectConversations,
  type DirectMessage,
  DirectMessageInput,
  type DirectThread,
  DirectUserId,
  TripInviteInput,
} from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { MESSAGES_PATH } from '@/lib/auth/routes';
import {
  ApiProblem,
  fetchConversations,
  fetchThread,
  sendMessageApi,
  sendTripInviteApi,
} from '@/lib/messages/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

// Ghi và đọc lại của trang /messages qua api Rust (docs/contract/messages.md).

export type SendState = {
  error?: string;
  notice?: string;
  /** Tin vừa gửi, để khung chat thêm ngay không chờ đọc lại. */
  message?: DirectMessage;
  at?: number;
};

const SIGN_IN_FIRST = 'Phiên đăng nhập đã hết. Đăng nhập lại để tiếp tục.';
const TRY_AGAIN = 'Chưa gửi được. Thử lại sau.';

async function signedIn(): Promise<boolean> {
  return isSupabaseConfigured && (await currentUser()) !== null;
}

function log(step: string, error: unknown) {
  const what = error instanceof ApiProblem ? `${error.status} ${error.slug}` : String(error);
  console.warn(`[messages] ${step} failed: ${what}`);
}

/** Câu tiếng Việt cho lỗi api, theo `type` (mục 2); không bao giờ hiện chữ gốc của lỗi 5xx. */
function problemMessage(e: unknown): string {
  if (!(e instanceof ApiProblem)) return TRY_AGAIN;
  switch (e.slug) {
    case 'unauthenticated':
      return SIGN_IN_FIRST;
    case 'recipient-not-found':
      return 'Không nhắn được cho người này nữa.';
    case 'profile-not-found':
      return 'Tài khoản chưa có hồ sơ. Đăng xuất rồi đăng nhập lại.';
    case 'trip-not-found':
      return 'Bạn không còn ở trong nhóm này.';
    case 'invite-expired':
      return 'Link mời của nhóm đã hết hạn. Người tạo nhóm cần làm link mới trước.';
    case 'trip-full':
      return 'Nhóm đã đủ 8 người.';
    case 'validation':
      if (e.pointers.includes('/body'))
        return 'Tin nhắn trống, quá dài hoặc có ký tự không hợp lệ.';
      if (e.pointers.includes('/tripId')) return 'Chọn một nhóm.';
      return 'Không nhắn được cho người này.';
    default:
      return e.status < 500 && e.detail ? e.detail : TRY_AGAIN;
  }
}

/** Gửi một tin (mục 4.3): `userId` và `body` từ form. */
export async function sendMessage(_prev: SendState, form: FormData): Promise<SendState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const parsed = DirectMessageInput.safeParse({
    userId: form.get('userId'),
    body: form.get('body') ?? '',
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.body?.[0] ?? fe.userId?.[0] ?? TRY_AGAIN };
  }
  try {
    const message = await sendMessageApi(parsed.data.userId, parsed.data.body);
    revalidatePath(MESSAGES_PATH, 'layout');
    return { message, at: Date.now() };
  } catch (e) {
    log('send', e);
    return { error: problemMessage(e) };
  }
}

/** Mời người đang trò chuyện vào một nhóm (mục 4.4): `userId` và `tripId` từ form; tên nhóm do api đọc. */
export async function inviteToTrip(_prev: SendState, form: FormData): Promise<SendState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const parsed = TripInviteInput.safeParse({
    userId: form.get('userId'),
    tripId: form.get('tripId'),
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.tripId?.[0] ?? fe.userId?.[0] ?? TRY_AGAIN };
  }
  try {
    const message = await sendTripInviteApi(parsed.data.userId, parsed.data.tripId);
    revalidatePath(MESSAGES_PATH, 'layout');
    const name = message.tripInvite?.tripName ?? 'nhóm';
    return { message, at: Date.now(), notice: `Đã gửi lời mời vào ${name}.` };
  } catch (e) {
    log('invite', e);
    return { error: problemMessage(e) };
  }
}

/**
 * Đọc lại một cuộc trò chuyện (mục 4.2) cho khung chat: sau khi Realtime kết nối (lại), hoặc để
 * đọc trang tin cũ hơn `before`. `null` khi không đọc được; khung chat giữ những gì đang có.
 */
export async function reloadThread(userId: string, before?: number): Promise<DirectThread | null> {
  if (!(await signedIn())) return null;
  const id = DirectUserId.safeParse(userId);
  if (!id.success) return null;
  if (before !== undefined && !(Number.isSafeInteger(before) && before > 0)) return null;
  try {
    return await fetchThread(id.data, before);
  } catch (e) {
    log('reload', e);
    return null;
  }
}

/** Đọc lại danh sách cuộc trò chuyện (mục 4.1) khi có tin mới; `null` khi không đọc được. */
export async function reloadConversations(): Promise<DirectConversations | null> {
  if (!(await signedIn())) return null;
  try {
    return await fetchConversations();
  } catch (e) {
    log('reload conversations', e);
    return null;
  }
}
