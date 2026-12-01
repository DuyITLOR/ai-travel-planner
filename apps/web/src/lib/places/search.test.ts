import { describe, expect, it } from 'vitest';
import { matchesQuery, rankSuggestions, searchText, type Searchable } from './search';

const row = (name: string, over: Partial<Searchable> = {}): Searchable & { id: string } => ({
  id: name,
  name,
  nameEn: null,
  district: 'Quận 1',
  categoryLabel: 'Nhà hàng',
  ...over,
});

describe('matchesQuery', () => {
  it('ignores Vietnamese tone marks and case', () => {
    expect(matchesQuery('Bảo tàng Mỹ thuật', 'bao TANG')).toBe(true);
    expect(matchesQuery('bao tang my thuat', 'Bảo Tàng')).toBe(true);
  });

  it('folds đ and Đ to d', () => {
    expect(matchesQuery('Dinh Độc Lập', 'doc lap')).toBe(true);
    expect(matchesQuery('Chợ Đêm', 'dem')).toBe(true);
    expect(matchesQuery('dinh doc lap', 'Đinh đôc')).toBe(true);
  });

  it('requires every word to match', () => {
    expect(matchesQuery('Bảo tàng Mỹ thuật', 'bao thuat')).toBe(true);
    expect(matchesQuery('Bảo tàng Mỹ thuật', 'bao chien')).toBe(false);
  });

  it('matches everything on an empty or blank query', () => {
    expect(matchesQuery('Chợ Bến Thành', '')).toBe(true);
    expect(matchesQuery('Chợ Bến Thành', '   ')).toBe(true);
  });

  it('searches English name, district and category label through searchText', () => {
    const r = row('Bảo tàng Chứng tích', {
      nameEn: 'War Remnants Museum',
      district: 'Quận 3',
      categoryLabel: 'Bảo tàng',
    });
    expect(matchesQuery(searchText(r), 'remnants')).toBe(true);
    expect(matchesQuery(searchText(r), 'quan 3')).toBe(true);
    expect(matchesQuery(searchText(row('Phở Hoà')), 'nha hang')).toBe(true);
    expect(matchesQuery(searchText(row('Phở Hoà')), 'museum')).toBe(false);
  });
});

describe('rankSuggestions', () => {
  it('returns [] for an empty or blank query', () => {
    expect(rankSuggestions([row('Phở Hoà')], '', 6)).toEqual([]);
    expect(rankSuggestions([row('Phở Hoà')], '  \t ', 6)).toEqual([]);
  });

  it('ranks name prefix, then word prefix, then other matches', () => {
    const rows = [
      row('Nhà hàng Ngon', { nameEn: 'Ngon pho house' }),
      row('Quán Phở Hoà'),
      row('Phở Lệ'),
    ];
    expect(rankSuggestions(rows, 'pho', 6).map((r) => r.name)).toEqual([
      'Phở Lệ',
      'Quán Phở Hoà',
      'Nhà hàng Ngon',
    ]);
  });

  it('keeps the original order within a rank', () => {
    const rows = [row('Phở B'), row('Phở A'), row('Phở C')];
    expect(rankSuggestions(rows, 'pho', 6).map((r) => r.name)).toEqual(['Phở B', 'Phở A', 'Phở C']);
  });

  it('drops rows that do not match every word', () => {
    const rows = [row('Bảo tàng Mỹ thuật'), row('Bảo tàng Lịch sử')];
    expect(rankSuggestions(rows, 'bao lich', 6).map((r) => r.name)).toEqual(['Bảo tàng Lịch sử']);
  });

  it('returns fewer than n when fewer match', () => {
    expect(rankSuggestions([row('Phở A'), row('Bún B')], 'pho', 6)).toHaveLength(1);
  });

  it('limits to n results', () => {
    const rows = Array.from({ length: 10 }, (_, i) => row(`Phở ${i}`));
    const out = rankSuggestions(rows, 'pho', 6);
    expect(out).toHaveLength(6);
    expect(out.map((r) => r.name)).toEqual(rows.slice(0, 6).map((r) => r.name));
  });
});
