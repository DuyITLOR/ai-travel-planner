'use server';

import { BusinessApplicationInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { TRAVEL_PROFILE_PATH } from '@/lib/auth/routes';
import { ApiProblem, applyBusinessApi } from '@/lib/business/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

// Nộp đơn doanh nghiệp từ trang hồ sơ (docs/contract/admin.md mục 4.2).

type Field = 'businessName' | 'contact' | 'detail' | 'placeId';

export type BusinessApplicationState = {
  error?: string;
  ok?: boolean;
  at?: number;
  fieldErrors?: Partial<Record<Field, string>>;
  /** Giá trị đã nhập, để form giữ lại khi lỗi. */
  values?: Record<Field, string>;
};

const SIGN_IN_FIRST = 'Phiên đăng nhập đã hết. Đăng nhập lại để tiếp tục.';
const TRY_AGAIN = 'Không gửi được đơn. Thử lại sau.';

const POINTER_MESSAGE: Record<Field, string> = {
  businessName: 'Tên doanh nghiệp cần 1–80 ký tự.',
  contact: 'Liên hệ cần 1–120 ký tự.',
  detail: 'Mô tả tối đa 500 ký tự, không có ký tự lạ.',
  placeId: 'Địa điểm không hợp lệ.',
};

/** Câu tiếng Việt cho lỗi api theo `type` (mục 2). */
function problem(e: unknown): Pick<BusinessApplicationState, 'error' | 'fieldErrors'> {
  if (!(e instanceof ApiProblem)) return { error: TRY_AGAIN };
  switch (e.slug) {
    case 'unauthenticated':
      return { error: SIGN_IN_FIRST };
    case 'application-pending':
      return { error: 'Bạn đã có một đơn đang chờ duyệt. Chờ admin xử lý rồi nộp lại.' };
    case 'already-verified-business':
      return { error: 'Tài khoản của bạn đã là doanh nghiệp.' };
    case 'profile-not-found':
      return { error: 'Tài khoản chưa có hồ sơ người dùng. Đăng xuất rồi đăng nhập lại.' };
    case 'validation': {
      const fieldErrors: Partial<Record<Field, string>> = {};
      for (const f of Object.keys(POINTER_MESSAGE) as Field[]) {
        if (e.pointers.includes(`/${f}`)) fieldErrors[f] = POINTER_MESSAGE[f];
      }
      return { error: 'Đơn chưa hợp lệ. Sửa các ô được đánh dấu.', fieldErrors };
    }
    default:
      return { error: e.status < 500 && e.detail ? e.detail : TRY_AGAIN };
  }
}

export async function applyBusiness(
  _prev: BusinessApplicationState,
  form: FormData,
): Promise<BusinessApplicationState> {
  const values: Record<Field, string> = {
    businessName: String(form.get('businessName') ?? ''),
    contact: String(form.get('contact') ?? ''),
    detail: String(form.get('detail') ?? ''),
    placeId: String(form.get('placeId') ?? ''),
  };
  if (!isSupabaseConfigured || !(await currentUser())) return { error: SIGN_IN_FIRST, values };

  const parsed = BusinessApplicationInput.safeParse({
    ...values,
    placeId: values.placeId || null,
  });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    const fieldErrors: Partial<Record<Field, string>> = {};
    for (const f of Object.keys(POINTER_MESSAGE) as Field[]) {
      const msg = fe[f]?.[0];
      if (msg) fieldErrors[f] = msg;
    }
    return { error: 'Đơn chưa hợp lệ. Sửa các ô được đánh dấu.', fieldErrors, values };
  }

  try {
    await applyBusinessApi(parsed.data);
  } catch (e) {
    const what = e instanceof ApiProblem ? `${e.status} ${e.slug}` : String(e);
    console.warn(`[business] apply failed: ${what}`);
    return { ...problem(e), values };
  }
  revalidatePath(TRAVEL_PROFILE_PATH);
  return { ok: true, at: Date.now() };
}
