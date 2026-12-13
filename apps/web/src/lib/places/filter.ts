import { openStatus, type LocalTime } from './hours';
import { CATEGORY_LABEL, DAYS, type Category, type PlaceSummary } from './types';

export type PlaceFilters = {
  q: string;
  category: Category | '';
  district: string;
  /**
   * "Mức giá" là mức chi **tối đa**: giữ điểm có `price_level` từ 1 tới mức đã chọn, nên điểm rẻ
   * hơn cũng hợp (`price_level` là mức chi thường gặp mỗi người, data/README.md: 1 < 50k,
   * 2 = 50–150k, 3 = 150–400k, 4 > 400k VND). Đang lọc giá thì điểm không có `price_level` hợp lệ
   * (1–4) bị bỏ, vì không biết nó có trong mức chi không. `null` là mọi mức giá. Ô chọn ghi mức
   * trên của mỗi mức ("Dưới 50k", "Tối đa 150k", "Tối đa 400k"); mức 4 giữ mọi điểm, trùng với
   * "Mọi mức giá", nên không có trong ô chọn (`?price=4` vẫn đọc được).
   */
  priceLevel: number | null;
  openNow: boolean;
  /** "Mở lúc": một thứ và một giờ chọn trước (`day` + `at`), tính mọi khung giờ mở của ngày đó. */
  openAt: LocalTime | null;
};

/** `HH:MM` từ 00:00 tới 23:59, đúng hai chữ số mỗi phần. */
const CLOCK = /^([01]\d|2[0-3]):([0-5]\d)$/;

function parseOpenAt(day: string, at: string): LocalTime | null {
  const match = CLOCK.exec(at);
  const weekday = DAYS.find((d) => d === day);
  if (!match || !weekday) return null;
  return { day: weekday, minutes: Number(match[1]) * 60 + Number(match[2]) };
}

/** Đọc bộ lọc từ query string; giá trị lạ bị bỏ qua thay vì báo lỗi. */
export function parseFilters(params: Record<string, string | string[] | undefined>): PlaceFilters {
  const one = (k: string) => {
    const v = params[k];
    return (Array.isArray(v) ? v[0] : v)?.trim() ?? '';
  };
  const category = one('category');
  const price = Number(one('price'));
  return {
    q: one('q').slice(0, 100),
    category: category in CATEGORY_LABEL ? (category as Category) : '',
    district: one('district').slice(0, 60),
    priceLevel: Number.isInteger(price) && price >= 1 && price <= 4 ? price : null,
    openNow: one('open') === '1',
    openAt: parseOpenAt(one('day'), one('at')),
  };
}

/** Nhãn ô chọn "Mức giá": mức trên của mỗi mức, vì bộ lọc giữ cả điểm rẻ hơn (`priceLevel`). */
export const PRICE_FILTER_LABEL: Record<number, string> = {
  1: 'Dưới 50k',
  2: 'Tối đa 150k',
  3: 'Tối đa 400k',
};

/** `price_level` từ 1 tới `max`; giá trị không phải mức 1–4 thì không hợp. */
function withinPriceLevel(level: number, max: number): boolean {
  return Number.isInteger(level) && level >= 1 && level <= 4 && level <= max;
}

/** Bỏ dấu tiếng Việt, chữ thường: "Phở Hoà" → "pho hoa". */
export function fold(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase();
}

export function filterPlaces(
  places: PlaceSummary[],
  f: PlaceFilters,
  now: LocalTime,
): PlaceSummary[] {
  const words = fold(f.q).split(/\s+/).filter(Boolean);
  return places.filter((p) => {
    if (f.category && p.category !== f.category) return false;
    if (f.district && p.district !== f.district) return false;
    if (f.priceLevel !== null && !withinPriceLevel(p.price_level, f.priceLevel)) return false;
    if (words.length) {
      const hay = fold(`${p.name} ${p.name_en ?? ''} ${p.district}`);
      if (!words.every((w) => hay.includes(w))) return false;
    }
    if (f.openNow && !openStatus(p.opening_hours, now).open) return false;
    if (f.openAt && !openStatus(p.opening_hours, f.openAt).open) return false;
    return true;
  });
}

/** Giá hiển thị trong danh sách: vé nếu có, không thì món rẻ nhất. */
export function priceLabel(p: Pick<PlaceSummary, 'ticket_price_vnd' | 'menu_items'>): string {
  if (p.ticket_price_vnd > 0) return `Vé ${shortVnd(p.ticket_price_vnd)}`;
  const paid = p.menu_items.map((m) => m.price_vnd).filter((v) => v > 0);
  return paid.length ? `Từ ${shortVnd(Math.min(...paid))}` : 'Miễn phí';
}

/** 60000 → "60k", 1500000 → "1,5tr", 0 → "0đ". */
export function shortVnd(vnd: number): string {
  if (vnd >= 1_000_000) {
    return `${(vnd / 1_000_000).toLocaleString('vi-VN', { maximumFractionDigits: 1 })}tr`;
  }
  if (vnd >= 1000) return `${(vnd / 1000).toLocaleString('vi-VN', { maximumFractionDigits: 1 })}k`;
  return `${vnd}đ`;
}

/** 60000 → "60.000đ", 0 → "Miễn phí". */
export function fullVnd(vnd: number): string {
  return vnd === 0 ? 'Miễn phí' : `${vnd.toLocaleString('vi-VN')}đ`;
}
