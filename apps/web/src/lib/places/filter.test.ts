import { describe, expect, it } from 'vitest';
import {
  PRICE_FILTER_LABEL,
  filterPlaces,
  fold,
  fullVnd,
  parseFilters,
  priceLabel,
  shortVnd,
} from './filter';
import type { OpeningHours, PlaceSummary } from './types';

const day = (slots: [string, string][]): OpeningHours => ({
  mon: slots,
  tue: slots,
  wed: slots,
  thu: slots,
  fri: slots,
  sat: slots,
  sun: slots,
});

const place = (over: Partial<PlaceSummary>): PlaceSummary => ({
  id: 'p001',
  name: 'Bảo tàng Chứng tích Chiến tranh',
  name_en: 'War Remnants Museum',
  category: 'museum',
  district: 'Quận 3',
  lat: 10.78,
  lon: 106.69,
  indoor_outdoor: 'indoor',
  ticket_price_vnd: 60000,
  price_level: 2,
  opening_hours: day([['07:30', '17:30']]),
  menu_items: [{ price_vnd: 60000 }],
  ...over,
});

const pho = place({
  id: 'p002',
  name: 'Phở Hoà Pasteur',
  name_en: null,
  category: 'restaurant',
  district: 'Quận 3',
  ticket_price_vnd: 0,
  price_level: 2,
  opening_hours: day([['06:00', '23:00']]),
  menu_items: [{ price_vnd: 0 }, { price_vnd: 95000 }, { price_vnd: 85000 }],
});

const all = [place({}), pho];
const noon = { day: 'mon' as const, minutes: 12 * 60 };
const none = parseFilters({});

describe('parseFilters', () => {
  it('bỏ qua giá trị lạ', () => {
    expect(parseFilters({ category: 'casino', price: '9', open: 'yes' })).toEqual(none);
  });

  it('đọc giá trị hợp lệ', () => {
    expect(parseFilters({ q: ' pho ', category: 'cafe', price: '2', open: '1' })).toMatchObject({
      q: 'pho',
      category: 'cafe',
      priceLevel: 2,
      openNow: true,
    });
  });
});

describe('filterPlaces', () => {
  it('tìm không phân biệt dấu', () => {
    expect(fold('Phở Hoà Đakao')).toBe('pho hoa dakao');
    expect(filterPlaces(all, { ...none, q: 'pho hoa' }, noon).map((p) => p.id)).toEqual(['p002']);
  });

  it('tìm cả tên tiếng Anh', () => {
    expect(filterPlaces(all, { ...none, q: 'war' }, noon).map((p) => p.id)).toEqual(['p001']);
  });

  it('lọc theo loại và đang mở', () => {
    expect(filterPlaces(all, { ...none, category: 'restaurant' }, noon)).toHaveLength(1);
    const night = { day: 'mon' as const, minutes: 20 * 60 };
    expect(filterPlaces(all, { ...none, openNow: true }, night).map((p) => p.id)).toEqual(['p002']);
  });
});

describe('lọc theo mức giá tối đa', () => {
  const at = (id: string, price_level: number) => place({ id, price_level });
  const levels = [at('p031', 1), at('p032', 2), at('p033', 3), at('p034', 4)];
  const ids = (priceLevel: number | null, list = levels) =>
    filterPlaces(list, { ...none, priceLevel }, noon).map((p) => p.id);

  it('mức 2 giữ mức 1 và 2, bỏ mức 3 và 4', () => {
    expect(ids(2)).toEqual(['p031', 'p032']);
  });

  it('mức 1 chỉ giữ mức 1, mức 4 giữ mọi điểm, không lọc thì giữ hết', () => {
    expect(ids(1)).toEqual(['p031']);
    expect(ids(4)).toEqual(['p031', 'p032', 'p033', 'p034']);
    expect(ids(null)).toEqual(['p031', 'p032', 'p033', 'p034']);
  });

  it('đang lọc giá thì bỏ điểm không có mức giá hợp lệ', () => {
    // Từ một hàng dữ liệu hỏng: kiểu nói `number`, giá trị thì không.
    const unknown = [
      place({ id: 'p041', price_level: null as unknown as number }),
      place({ id: 'p042', price_level: 0 }),
    ];
    expect(ids(4, [...levels, ...unknown])).toEqual(['p031', 'p032', 'p033', 'p034']);
    expect(ids(null, unknown)).toEqual(['p041', 'p042']);
  });

  it('ô chọn ghi mức trên của mỗi mức, không có mức 4', () => {
    expect(PRICE_FILTER_LABEL).toEqual({ 1: 'Dưới 50k', 2: 'Tối đa 150k', 3: 'Tối đa 400k' });
  });
});

describe('giá', () => {
  it('ưu tiên giá vé, không thì món rẻ nhất có trả tiền', () => {
    expect(priceLabel(place({}))).toBe('Vé 60k');
    expect(priceLabel(pho)).toBe('Từ 85k');
    expect(priceLabel(place({ ticket_price_vnd: 0, menu_items: [{ price_vnd: 0 }] }))).toBe(
      'Miễn phí',
    );
  });

  it('định dạng tiền', () => {
    expect(shortVnd(1_500_000)).toBe('1,5tr');
    expect(shortVnd(45_500)).toBe('45,5k');
    expect(fullVnd(60000)).toBe('60.000đ');
    expect(fullVnd(0)).toBe('Miễn phí');
  });
});

describe('mở cửa lúc một thứ và giờ chọn trước', () => {
  it('đọc thứ và giờ HH:MM', () => {
    expect(parseFilters({ day: 'sat', at: '14:30' }).openAt).toEqual({
      day: 'sat',
      minutes: 14 * 60 + 30,
    });
  });

  it('bỏ qua thứ hoặc giờ không hợp lệ, hay thiếu một trong hai', () => {
    for (const params of [
      { day: 'xyz', at: '14:30' },
      { day: 'sat', at: '25:00' },
      { day: 'sat', at: '9:5' },
      { day: 'sat', at: '14:30:00' },
      { day: 'sat', at: '24:00' },
      { day: 'sat' },
      { at: '14:30' },
      { day: '__proto__', at: '10:00' },
    ]) {
      expect(parseFilters(params).openAt, JSON.stringify(params)).toBeNull();
    }
  });

  it('tính mọi khung giờ mở trong ngày, kể cả nghỉ trưa', () => {
    const lunchBreak = place({
      id: 'p010',
      opening_hours: day([
        ['07:00', '11:30'],
        ['13:30', '17:00'],
      ]),
    });
    const at = (minutes: number) => ({ ...none, openAt: { day: 'mon' as const, minutes } });
    expect(filterPlaces([lunchBreak], at(12 * 60), noon)).toEqual([]);
    expect(filterPlaces([lunchBreak], at(14 * 60), noon)).toEqual([lunchBreak]);
  });

  it('theo đúng thứ đã chọn, không phải hôm nay', () => {
    const weekendOnly = place({
      id: 'p011',
      opening_hours: { ...day([]), sat: [['08:00', '20:00']], sun: [['08:00', '20:00']] },
    });
    const at = (d: 'mon' | 'sat') => ({ ...none, openAt: { day: d, minutes: 10 * 60 } });
    expect(filterPlaces([weekendOnly], at('mon'), { day: 'sat', minutes: 10 * 60 })).toEqual([]);
    expect(filterPlaces([weekendOnly], at('sat'), noon)).toEqual([weekendOnly]);
  });

  it('khung giờ kéo quá nửa đêm vẫn tính sang sáng hôm sau', () => {
    const bar = place({
      id: 'p012',
      opening_hours: { ...day([]), sat: [['18:00', '26:00']] },
    });
    const sun = (minutes: number) => ({ ...none, openAt: { day: 'sun' as const, minutes } });
    expect(filterPlaces([bar], sun(60), noon)).toEqual([bar]);
    expect(filterPlaces([bar], sun(3 * 60), noon)).toEqual([]);
  });
});
