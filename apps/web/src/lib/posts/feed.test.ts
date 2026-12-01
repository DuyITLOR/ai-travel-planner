import { describe, expect, it } from 'vitest';
import { feedHref, parseCursor, parseFeedFilter, topPlaceIds } from './feed';

describe('parseFeedFilter', () => {
  it('nhận các bộ lọc hợp lệ', () => {
    expect(parseFeedFilter('photos', false)).toBe('photos');
    expect(parseFeedFilter(['promo'], false)).toBe('promo');
    expect(parseFeedFilter('mine', true)).toBe('mine');
  });

  it('giá trị lạ, hoặc "mine" khi chưa đăng nhập, quay về all', () => {
    expect(parseFeedFilter(undefined, true)).toBe('all');
    expect(parseFeedFilter('hot', true)).toBe('all');
    expect(parseFeedFilter('mine', false)).toBe('all');
  });
});

describe('parseCursor', () => {
  it('nhận timestamptz dạng PostgREST trả về', () => {
    expect(parseCursor('2026-12-01T10:00:00.123456+00:00')).toBe(
      '2026-12-01T10:00:00.123456+00:00',
    );
    expect(parseCursor('2026-12-01T10:00:00Z')).toBe('2026-12-01T10:00:00Z');
  });

  it.each(['2026', 'abc', '2026-12-01', '2026-13-40T99:99:99Z', '', "x' or 1=1"])(
    'bỏ qua %j thay vì gửi xuống database',
    (v) => {
      expect(parseCursor(v)).toBeUndefined();
    },
  );
});

describe('feedHref', () => {
  it('giữ bộ lọc và con trỏ trang', () => {
    expect(feedHref('all')).toBe('/community');
    expect(feedHref('photos')).toBe('/community?filter=photos');
    expect(feedHref('promo', '2026-12-01T10:00:00+00:00')).toBe(
      '/community?filter=promo&before=2026-12-01T10%3A00%3A00%2B00%3A00',
    );
  });
});

describe('topPlaceIds', () => {
  it('đếm, bỏ bài không gắn địa điểm, nhiều nhất trước', () => {
    expect(topPlaceIds(['p002', null, 'p001', 'p002', 'p003', 'p001', 'p002'], 2)).toEqual([
      { id: 'p002', count: 3 },
      { id: 'p001', count: 2 },
    ]);
  });

  it('hoà thì xếp theo id', () => {
    expect(topPlaceIds(['p009', 'p004'], 5).map((p) => p.id)).toEqual(['p004', 'p009']);
  });
});
