import { z } from 'zod';

// Hồ sơ du lịch: docs/contract/travel-profile.md, mục 3 và 4.2.
// Khớp tay với apps/api/src/travel_profile/model.rs; đổi một bên thì đổi bên kia cùng PR.

/** Tag sở thích theo thứ tự của contract: bộ tag của `places.interests` (data/README.md). */
export const INTERESTS = [
  'history',
  'culture',
  'art',
  'architecture',
  'religion',
  'nature',
  'photography',
  'food',
  'street_food',
  'cafe',
  'nightlife',
  'shopping',
  'entertainment',
  'local_life',
  'family',
  'music',
  'view',
] as const;
export type Interest = (typeof INTERESTS)[number];

/** Nhịp đi: 3–4, 5–6, từ 7 điểm một ngày. */
export const PACES = ['relaxed', 'moderate', 'packed'] as const;
export type Pace = (typeof PACES)[number];

/** Mức chi thường cho một ngày, một người. Là mã khoảng, không phải số tiền. */
export const DAILY_BUDGETS = ['under_300k', '300k_500k', '500k_1m', 'over_1m'] as const;
export type DailyBudget = (typeof DAILY_BUDGETS)[number];

export const FREE_TIMES = ['weekday_evening', 'saturday', 'sunday'] as const;
export type FreeTime = (typeof FREE_TIMES)[number];

/**
 * Response của `GET` và `PUT /me/travel-profile`. Các mã là chuỗi mở: bản sau của contract
 * có thể thêm tag hay mã mới (mục 5) và client phải hiện được mã lạ.
 */
export const TravelProfile = z
  .object({
    interests: z.array(z.string()),
    pace: z.string().nullable(),
    dailyBudget: z.string().nullable(),
    freeTimes: z.array(z.string()),
    /** RFC 3339, UTC; `null` khi chưa lưu lần nào. */
    updatedAt: z.string().nullable(),
  })
  .passthrough();
export type TravelProfile = z.infer<typeof TravelProfile>;

const code = <T extends readonly [string, ...string[]]>(values: T, message: string) =>
  z.enum(values, { errorMap: () => ({ message }) });

/** Body của `PUT /me/travel-profile`, cũng là dữ liệu của form. Đủ bốn trường, không mặc định. */
export const TravelProfileInput = z.object({
  interests: z.array(code(INTERESTS, 'Sở thích không hợp lệ.')),
  pace: code(PACES, 'Nhịp đi không hợp lệ.').nullable(),
  dailyBudget: code(DAILY_BUDGETS, 'Mức chi không hợp lệ.').nullable(),
  freeTimes: z.array(code(FREE_TIMES, 'Thời gian rảnh không hợp lệ.')),
});
export type TravelProfileInput = z.infer<typeof TravelProfileInput>;
