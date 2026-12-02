import type { DailyBudget, FreeTime, Interest, Pace } from '@atp/shared';

// Nhãn tiếng Việt cho các mã của hồ sơ du lịch (docs/contract/travel-profile.md, mục 3).

const INTEREST_LABEL: Record<Interest, string> = {
  history: 'Lịch sử',
  culture: 'Văn hoá',
  art: 'Nghệ thuật',
  architecture: 'Kiến trúc',
  religion: 'Chùa, nhà thờ, đền',
  nature: 'Thiên nhiên',
  photography: 'Chụp ảnh',
  food: 'Ăn uống',
  street_food: 'Ẩm thực đường phố',
  cafe: 'Cà phê',
  nightlife: 'Về đêm',
  shopping: 'Mua sắm',
  entertainment: 'Vui chơi giải trí',
  local_life: 'Đời sống địa phương',
  family: 'Đi cùng gia đình',
  music: 'Nhạc sống',
  view: 'Ngắm cảnh',
};

/** Tag mà bản web này chưa biết (contract mục 5 cho phép thêm) thì hiện nguyên mã. */
export function interestLabel(code: string): string {
  return (INTEREST_LABEL as Record<string, string | undefined>)[code] ?? code;
}

export const PACE_LABEL: Record<Pace, { name: string; hint: string }> = {
  relaxed: { name: 'Thong thả', hint: '3–4 điểm/ngày' },
  moderate: { name: 'Vừa phải', hint: '5–6 điểm/ngày' },
  packed: { name: 'Dày', hint: '7+ điểm/ngày' },
};

export const DAILY_BUDGET_LABEL: Record<DailyBudget, string> = {
  under_300k: 'Dưới 300k',
  '300k_500k': '300k – 500k',
  '500k_1m': '500k – 1 triệu',
  over_1m: 'Trên 1 triệu',
};

export const FREE_TIME_LABEL: Record<FreeTime, string> = {
  weekday_evening: 'Tối ngày thường',
  saturday: 'Thứ Bảy',
  sunday: 'Chủ nhật',
};
