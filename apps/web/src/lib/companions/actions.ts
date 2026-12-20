'use server';

import { CompanionUserId, ReportInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { COMPANIONS_PATH } from '@/lib/auth/routes';
import { ApiProblem, reportApi, setBlockedApi, setPublicApi } from '@/lib/companions/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

// Ghi của trang /companions qua api Rust (docs/contract/companions.md).

export type ActionState = {
  error?: string;
  notice?: string;
  ok?: boolean;
  at?: number;
  /** `setPublic`: giá trị đã lưu gần nhất trong lần mở trang này (chưa lưu lần nào thì không có). */
  isPublic?: boolean;
};

const SIGN_IN_FIRST = 'Phiên đăng nhập đã hết. Đăng nhập lại để tiếp tục.';
const TRY_AGAIN = 'Không lưu được. Thử lại sau.';

async function signedIn(): Promise<boolean> {
  return isSupabaseConfigured && (await currentUser()) !== null;
}

function log(step: string, error: unknown) {
  const what = error instanceof ApiProblem ? `${error.status} ${error.slug}` : String(error);
  console.warn(`[companions] ${step} failed: ${what}`);
}

/** Câu tiếng Việt cho lỗi api, theo `type` (mục 2). `profileMissing` khác nhau theo endpoint. */
function problemMessage(e: unknown, profileMissing: string): string {
  if (!(e instanceof ApiProblem)) return TRY_AGAIN;
  switch (e.slug) {
    case 'unauthenticated':
      return SIGN_IN_FIRST;
    case 'profile-not-found':
      return profileMissing;
    case 'validation':
      if (e.pointers.includes('/reason')) return 'Chọn một lý do báo cáo.';
      if (e.pointers.includes('/detail')) return 'Ghi chú quá dài hoặc có ký tự không hợp lệ.';
      return 'Không thể thực hiện với người dùng này.';
    default:
      return e.status < 500 && e.detail ? e.detail : TRY_AGAIN;
  }
}

const NO_SUCH_USER = 'Không tìm thấy người dùng này.';

/**
 * Bật hoặc tắt hồ sơ công khai; `isPublic` là giá trị muốn đặt ('1' hay '0'). Trả về giá trị api
 * đã lưu; lỗi thì giữ giá trị của lần lưu trước, để trang không quay về props đã cũ.
 *
 * Chỉ khi bật mới tải lại trang (cần gợi ý mới). Tắt thì trang tự ẩn gợi ý từ `isPublic` trả về:
 * tải lại thêm hai lượt gọi api, mỗi lượt vài vòng tới database ở Sydney (~200 ms một vòng).
 */
export async function setPublic(prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST, isPublic: prev.isPublic };
  const wanted = form.get('isPublic') === '1';
  let saved: boolean;
  try {
    ({ isPublic: saved } = await setPublicApi(wanted));
  } catch (e) {
    log('set public', e);
    return {
      error: problemMessage(e, 'Lưu hồ sơ du lịch trước khi bật công khai.'),
      isPublic: prev.isPublic,
    };
  }
  if (saved) revalidatePath(COMPANIONS_PATH);
  return { ok: true, at: Date.now(), isPublic: saved };
}

/** Chặn hoặc bỏ chặn `userId`, theo `intent` ('block' hay 'unblock'). */
export async function changeBlock(_prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const userId = CompanionUserId.safeParse(form.get('userId'));
  if (!userId.success) return { error: NO_SUCH_USER };
  const block = form.get('intent') === 'block';
  try {
    await setBlockedApi(userId.data, block);
  } catch (e) {
    log(block ? 'block' : 'unblock', e);
    return { error: problemMessage(e, NO_SUCH_USER) };
  }
  revalidatePath(COMPANIONS_PATH);
  const name = String(form.get('name') ?? '').trim() || 'Người này';
  return {
    ok: true,
    at: Date.now(),
    notice: block ? `Đã chặn ${name}.` : `Đã bỏ chặn ${name}.`,
  };
}

/** Báo cáo `userId`; ô "Chặn luôn người này" (`block`) chặn ngay sau khi báo cáo. */
export async function reportUser(_prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const parsed = ReportInput.safeParse({
    userId: form.get('userId'),
    reason: form.get('reason'),
    detail: form.get('detail') ?? null,
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.reason?.[0] ?? fe.detail?.[0] ?? fe.userId?.[0] ?? TRY_AGAIN };
  }
  const { userId, reason, detail } = parsed.data;
  try {
    await reportApi(userId, reason, detail);
  } catch (e) {
    log('report', e);
    return { error: problemMessage(e, NO_SUCH_USER) };
  }
  if (form.get('block') === 'on') {
    try {
      await setBlockedApi(userId, true);
    } catch (e) {
      log('block after report', e);
      revalidatePath(COMPANIONS_PATH);
      return { error: 'Đã gửi báo cáo, nhưng chưa chặn được. Thử bấm Chặn lại sau.' };
    }
  }
  revalidatePath(COMPANIONS_PATH);
  return { ok: true, at: Date.now(), notice: 'Đã gửi báo cáo. Cảm ơn bạn.' };
}
