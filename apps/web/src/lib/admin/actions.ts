'use server';

import { AdminReviewInput, PlaceReportReviewInput, ReportReviewInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import {
  ApiProblem,
  reviewApplicationApi,
  reviewPlaceReportApi,
  reviewPostApi,
  reviewReportApi,
  setBusinessApi,
  setCompanionVisibilityApi,
} from '@/lib/admin/api';
import { ADMIN_PATH } from '@/lib/auth/routes';
import { isUuid } from '@/lib/posts/image';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

// Nút của các trang /admin (docs/contract/admin.md mục 5). api kiểm quyền admin; ở đây chỉ kiểm
// phiên để không gọi api vô ích, và đổi lỗi thành câu tiếng Việt.

export type AdminActionState = { error?: string; notice?: string; ok?: boolean; at?: number };

const SIGN_IN_FIRST = 'Phiên đăng nhập đã hết. Đăng nhập lại để tiếp tục.';
const NOT_ADMIN = 'Tài khoản của bạn không có quyền quản trị.';
const ALREADY_REVIEWED = 'Mục này đã được xử lý trước đó. Danh sách vừa được tải lại.';
const TRY_AGAIN = 'Không lưu được. Thử lại sau.';

async function signedIn(): Promise<boolean> {
  return isSupabaseConfigured && (await currentUser()) !== null;
}

function log(step: string, error: unknown) {
  const what = error instanceof ApiProblem ? `${error.status} ${error.slug}` : String(error);
  console.warn(`[admin] ${step} failed: ${what}`);
}

/** Câu tiếng Việt cho lỗi api theo `type` (mục 2); `notFound` khác nhau theo endpoint. */
function problemMessage(e: unknown, notFound: string): string {
  if (!(e instanceof ApiProblem)) return TRY_AGAIN;
  switch (e.slug) {
    case 'unauthenticated':
      return SIGN_IN_FIRST;
    case 'not-admin':
      return NOT_ADMIN;
    case 'already-reviewed':
      return ALREADY_REVIEWED;
    case 'post-not-found':
    case 'application-not-found':
    case 'report-not-found':
    case 'profile-not-found':
      return notFound;
    case 'validation':
      if (e.pointers.includes('/note')) return 'Lý do cần 1–500 ký tự, không có ký tự lạ.';
      if (e.pointers.includes('/hideProfile')) return 'Chỉ ẩn khỏi gợi ý khi đánh dấu đã xử lý.';
      return 'Yêu cầu không hợp lệ. Tải lại trang rồi thử lại.';
    default:
      return e.status < 500 && e.detail ? e.detail : TRY_AGAIN;
  }
}

/** Lỗi api thành state; `already-reviewed` tải lại danh sách để mục đó rời tab "chờ". */
async function failed(step: string, e: unknown, notFound: string): Promise<AdminActionState> {
  log(step, e);
  if (e instanceof ApiProblem && e.slug === 'already-reviewed')
    revalidatePath(ADMIN_PATH, 'layout');
  return { error: problemMessage(e, notFound) };
}

function done(notice: string): AdminActionState {
  revalidatePath(ADMIN_PATH, 'layout');
  return { ok: true, at: Date.now(), notice };
}

function firstError(fe: Record<string, string[] | undefined>, fields: string[]): string {
  for (const f of fields) {
    const msg = fe[f]?.[0];
    if (msg) return msg;
  }
  return 'Yêu cầu không hợp lệ.';
}

function reviewFields(form: FormData) {
  return AdminReviewInput.safeParse({
    decision: form.get('decision'),
    note: form.get('note') ?? null,
  });
}

/** Duyệt hay từ chối một bài quảng bá (mục 5.3). */
export async function reviewPost(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const postId = String(form.get('postId') ?? '');
  if (!isUuid(postId)) return { error: 'Không tìm thấy bài này.' };
  const input = reviewFields(form);
  if (!input.success)
    return { error: firstError(input.error.flatten().fieldErrors, ['decision', 'note']) };
  try {
    await reviewPostApi(postId, input.data);
  } catch (e) {
    return failed('review post', e, 'Không tìm thấy bài này.');
  }
  return done(input.data.decision === 'approve' ? 'Đã duyệt bài.' : 'Đã từ chối bài.');
}

/** Duyệt hay từ chối một đơn doanh nghiệp (mục 5.5). */
export async function reviewApplication(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const applicationId = String(form.get('applicationId') ?? '');
  if (!isUuid(applicationId)) return { error: 'Không tìm thấy đơn này.' };
  const input = reviewFields(form);
  if (!input.success)
    return { error: firstError(input.error.flatten().fieldErrors, ['decision', 'note']) };
  try {
    await reviewApplicationApi(applicationId, input.data);
  } catch (e) {
    return failed('review application', e, 'Không tìm thấy đơn này.');
  }
  return done(input.data.decision === 'approve' ? 'Đã duyệt đơn.' : 'Đã từ chối đơn.');
}

/** Thu hồi quyền doanh nghiệp (mục 5.7); bài cũ giữ nguyên. */
export async function revokeBusiness(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const userId = String(form.get('userId') ?? '');
  if (!isUuid(userId)) return { error: 'Không tìm thấy tài khoản này.' };
  try {
    await setBusinessApi(userId, false);
  } catch (e) {
    return failed('revoke business', e, 'Không tìm thấy tài khoản này.');
  }
  return done('Đã thu hồi quyền doanh nghiệp.');
}

/** Bỏ ẩn một người khỏi gợi ý bạn đồng hành (mục 5.10); báo cáo không đổi. */
export async function unhideFromCompanions(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const userId = String(form.get('userId') ?? '');
  if (!isUuid(userId)) return { error: 'Không tìm thấy tài khoản này.' };
  try {
    await setCompanionVisibilityApi(userId, false);
  } catch (e) {
    return failed('unhide from companions', e, 'Không tìm thấy tài khoản này.');
  }
  return done('Đã bỏ ẩn khỏi gợi ý.');
}

/** Xử lý hay bỏ qua một báo cáo (mục 5.9); ô "ẩn khỏi gợi ý" là `hideProfile`. */
export async function reviewReport(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const reportId = String(form.get('reportId') ?? '');
  if (!isUuid(reportId)) return { error: 'Không tìm thấy báo cáo này.' };
  const input = ReportReviewInput.safeParse({
    decision: form.get('decision'),
    hideProfile: form.get('hideProfile') === 'on',
    note: form.get('note') ?? null,
  });
  if (!input.success) {
    return {
      error: firstError(input.error.flatten().fieldErrors, ['decision', 'hideProfile', 'note']),
    };
  }
  try {
    await reviewReportApi(reportId, input.data);
  } catch (e) {
    return failed('review report', e, 'Không tìm thấy báo cáo này.');
  }
  return done(input.data.decision === 'resolve' ? 'Đã đánh dấu đã xử lý.' : 'Đã bỏ qua báo cáo.');
}

/** Đánh dấu một báo cáo địa điểm đã xử lý hay bỏ qua (mục 5.12); địa điểm không đổi. */
export async function reviewPlaceReport(
  _prev: AdminActionState,
  form: FormData,
): Promise<AdminActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const reportId = String(form.get('reportId') ?? '');
  if (!isUuid(reportId)) return { error: 'Không tìm thấy báo cáo này.' };
  const input = PlaceReportReviewInput.safeParse({
    decision: form.get('decision'),
    note: form.get('note') ?? null,
  });
  if (!input.success) {
    return { error: firstError(input.error.flatten().fieldErrors, ['decision', 'note']) };
  }
  try {
    await reviewPlaceReportApi(reportId, input.data);
  } catch (e) {
    return failed('review place report', e, 'Không tìm thấy báo cáo này.');
  }
  return done(input.data.decision === 'resolve' ? 'Đã đánh dấu đã xử lý.' : 'Đã bỏ qua báo cáo.');
}
