'use server';

import { PlaceReportInput } from '@atp/shared';
import { ApiProblem, reportPlaceApi } from '@/lib/places/reportApi';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';

export type PlaceReportState = { error?: string; ok?: boolean; at?: number };

const SIGN_IN_FIRST = 'Phiên đăng nhập đã hết. Đăng nhập lại để tiếp tục.';
const TRY_AGAIN = 'Không gửi được. Thử lại sau.';

/** Câu tiếng Việt cho lỗi api, theo `type` (docs/contract/admin.md mục 2). */
function problemMessage(e: unknown): string {
  if (!(e instanceof ApiProblem)) return TRY_AGAIN;
  switch (e.slug) {
    case 'unauthenticated':
      return SIGN_IN_FIRST;
    case 'place-not-found':
      return 'Không tìm thấy địa điểm này.';
    case 'profile-not-found':
      return 'Tài khoản của bạn chưa có hồ sơ. Đăng nhập lại rồi thử lại.';
    case 'validation':
      return 'Báo cáo không hợp lệ. Kiểm tra lại lỗi đã chọn và ghi chú.';
    default:
      return TRY_AGAIN;
  }
}

/** Gửi một báo cáo sai thông tin địa điểm cho admin (mục 4.3). */
export async function reportPlace(
  _prev: PlaceReportState,
  form: FormData,
): Promise<PlaceReportState> {
  if (!isSupabaseConfigured || (await currentUser()) === null) return { error: SIGN_IN_FIRST };
  const input = PlaceReportInput.safeParse({
    placeId: form.get('placeId'),
    itineraryId: form.get('itineraryId'),
    reason: form.get('reason'),
    detail: form.get('detail') ?? null,
  });
  if (!input.success) {
    const fe = input.error.flatten().fieldErrors;
    return {
      error:
        fe.reason?.[0] ?? fe.detail?.[0] ?? fe.placeId?.[0] ?? fe.itineraryId?.[0] ?? TRY_AGAIN,
    };
  }
  try {
    await reportPlaceApi(input.data);
  } catch (e) {
    const what = e instanceof ApiProblem ? `${e.status} ${e.slug}` : String(e);
    console.warn(`[places] report failed: ${what}`);
    return { error: problemMessage(e) };
  }
  return { ok: true, at: Date.now() };
}
