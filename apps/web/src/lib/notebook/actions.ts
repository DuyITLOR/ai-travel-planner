'use server';

import { CheckInInput, ReviewInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { EXPLORE_PATH, NOTEBOOK_PATH } from '@/lib/auth/routes';
import { ApiProblem, checkInApi, reviewApi, setSavedApi } from '@/lib/notebook/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

// Ghi vào sổ địa điểm qua api Rust (docs/contract/notebook.md). Dùng chung cho trang /notebook
// và trang chi tiết địa điểm.

/** `signInRequired`: phiên đã hết, web hiện link đăng nhập cạnh lỗi. */
export type ActionState = { error?: string; signInRequired?: boolean; ok?: boolean; at?: number };

const SIGN_IN_FIRST = 'Đăng nhập để dùng sổ địa điểm.';
const TRY_AGAIN = 'Không lưu được. Thử lại sau.';

async function signedIn(): Promise<boolean> {
  return isSupabaseConfigured && (await currentUser()) !== null;
}

function log(step: string, error: unknown) {
  const what = error instanceof ApiProblem ? `${error.status} ${error.slug}` : String(error);
  console.warn(`[notebook] ${step} failed: ${what}`);
}

/** Câu tiếng Việt cho lỗi api, theo `type` (mục 2). */
function problemMessage(e: unknown): string {
  if (!(e instanceof ApiProblem)) return TRY_AGAIN;
  switch (e.slug) {
    case 'unauthenticated':
      return SIGN_IN_FIRST;
    case 'place-not-found':
      return 'Không tìm thấy địa điểm này.';
    case 'profile-not-found':
      return 'Tài khoản chưa có hồ sơ. Đăng xuất rồi đăng nhập lại.';
    case 'checkin-required':
      return 'Check-in nơi này trước khi viết review.';
    case 'validation':
      if (e.pointers.includes('/rating')) return 'Chọn số sao từ 1 đến 5.';
      if (e.pointers.includes('/body')) return 'Nhận xét quá dài hoặc có ký tự không hợp lệ.';
      if (e.pointers.includes('/note')) return 'Ghi chú quá dài hoặc có ký tự không hợp lệ.';
      return TRY_AGAIN;
    default:
      return e.status < 500 && e.detail ? e.detail : TRY_AGAIN;
  }
}

function refresh(placeId: string) {
  revalidatePath(NOTEBOOK_PATH);
  revalidatePath(EXPLORE_PATH);
  revalidatePath(`/places/${placeId}`);
}

const PLACE_ID = /^p\d{3}$/;

/** Lưu hoặc bỏ lưu; `saved` là trạng thái trước khi bấm. Cả hai chiều idempotent ở api. */
export async function toggleSaved(form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST, signInRequired: true };
  const placeId = String(form.get('placeId') ?? '');
  if (!PLACE_ID.test(placeId)) return { error: 'Không tìm thấy địa điểm này.' };
  const saved = form.get('saved') === '1';
  try {
    await setSavedApi(placeId, !saved);
  } catch (e) {
    log('save', e);
    refresh(placeId);
    const signInRequired = e instanceof ApiProblem && e.slug === 'unauthenticated';
    return { error: problemMessage(e), signInRequired };
  }
  refresh(placeId);
  return { ok: true, at: Date.now() };
}

export async function checkIn(_prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const parsed = CheckInInput.safeParse({
    placeId: form.get('placeId'),
    note: form.get('note') ?? null,
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.note?.[0] ?? fe.placeId?.[0] ?? TRY_AGAIN };
  }
  try {
    await checkInApi(parsed.data.placeId, parsed.data.note);
  } catch (e) {
    log('check in', e);
    return { error: problemMessage(e) };
  }
  refresh(parsed.data.placeId);
  return { ok: true, at: Date.now() };
}

export async function submitReview(_prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return { error: SIGN_IN_FIRST };
  const parsed = ReviewInput.safeParse({
    placeId: form.get('placeId'),
    rating: form.get('rating') ?? '',
    body: form.get('body') ?? null,
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.rating?.[0] ?? fe.body?.[0] ?? fe.placeId?.[0] ?? TRY_AGAIN };
  }
  try {
    await reviewApi(parsed.data.placeId, parsed.data.rating, parsed.data.body);
  } catch (e) {
    log('review', e);
    return { error: problemMessage(e) };
  }
  refresh(parsed.data.placeId);
  return { ok: true, at: Date.now() };
}
