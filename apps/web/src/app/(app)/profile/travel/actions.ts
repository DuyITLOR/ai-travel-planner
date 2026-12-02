'use server';

import { TravelProfileInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { ApiProblem } from '@/lib/api-server';
import { TRAVEL_PROFILE_PATH } from '@/lib/auth/routes';
import { putTravelProfile } from '@/lib/profile/api';
import { currentUser } from '@/lib/supabase/server';

// Hồ sơ du lịch được lưu qua api Rust (docs/contract/travel-profile.md, mục 4.2).
// Supabase ở đây chỉ để biết ai đang đăng nhập.

/** Các lựa chọn đang hiện trên form. Là chuỗi thô: form giữ lại cả khi lưu không thành. */
export type TravelProfileValues = {
  interests: string[];
  pace: string | null;
  dailyBudget: string | null;
  freeTimes: string[];
};

export type TravelProfileFormState = {
  /** Lỗi chung, hiện phía trên form. */
  error?: string;
  /** Thời điểm lưu thành công gần nhất (ms), để form hiện "Đã lưu lúc …". */
  savedAt?: number;
  values: TravelProfileValues;
};

function strings(form: FormData, name: string): string[] {
  return form.getAll(name).filter((v): v is string => typeof v === 'string');
}

/** Ô "Chưa chọn" gửi chuỗi rỗng; không chọn ô nào thì không có trường. Cả hai là `null`. */
function choice(form: FormData, name: string): string | null {
  const value = form.get(name);
  return typeof value === 'string' && value !== '' ? value : null;
}

/** Câu tiếng Việt cho lỗi api, theo slug của problem type. */
function saveError(e: unknown): string {
  if (e instanceof ApiProblem) {
    if (e.slug === 'unauthenticated') return 'Phiên đăng nhập đã hết. Đăng nhập lại rồi lưu.';
    if (e.slug === 'validation') return 'Lựa chọn không hợp lệ. Tải lại trang rồi thử lại.';
    if (e.slug === 'profile-not-found') {
      return 'Tài khoản chưa có hồ sơ người dùng. Đăng xuất rồi đăng nhập lại.';
    }
  }
  return 'Không lưu được hồ sơ. Thử lại sau.';
}

export async function saveTravelProfile(
  _prev: TravelProfileFormState,
  form: FormData,
): Promise<TravelProfileFormState> {
  const values: TravelProfileValues = {
    interests: strings(form, 'interests'),
    pace: choice(form, 'pace'),
    dailyBudget: choice(form, 'dailyBudget'),
    freeTimes: strings(form, 'freeTimes'),
  };

  if (!(await currentUser())) return { error: 'Đăng nhập để lưu hồ sơ.', values };

  // Kiểm tra trước để báo lỗi bằng tiếng Việt; api kiểm tra lại cùng luật.
  const parsed = TravelProfileInput.safeParse(values);
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    const first = fe.interests?.[0] ?? fe.pace?.[0] ?? fe.dailyBudget?.[0] ?? fe.freeTimes?.[0];
    return { error: first ?? 'Lựa chọn không hợp lệ.', values };
  }

  try {
    const saved = await putTravelProfile(parsed.data);
    revalidatePath(TRAVEL_PROFILE_PATH);
    return {
      savedAt: Date.now(),
      // Bản api trả về: đã gộp trùng và xếp theo thứ tự của contract.
      values: {
        interests: saved.interests,
        pace: saved.pace,
        dailyBudget: saved.dailyBudget,
        freeTimes: saved.freeTimes,
      },
    };
  } catch (e) {
    const what = e instanceof Error ? e.message : String(e);
    console.warn(`[profile] save travel profile failed: ${what}`);
    return { error: saveError(e), values };
  }
}
