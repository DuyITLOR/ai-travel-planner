import type { Notebook } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import { averageLabel, dateLabel, notebookLists, starText } from './view';

const places = [
  { id: 'p001', district: 'Quận 1' },
  { id: 'p002', district: 'Quận 1' },
  { id: 'p003', district: 'Quận 3' },
  { id: 'p004', district: 'Bình Thạnh' },
];

const at = '2026-12-08T03:10:00.000Z';

function book(saved: string[], visits: string[]): Notebook {
  return {
    saved: saved.map((placeId) => ({ placeId, savedAt: at })),
    visits: visits.map((placeId) => ({ placeId, visitedAt: at, note: null, review: null })),
  };
}

describe('notebookLists', () => {
  it('nơi đã check-in không nằm trong Muốn đi, dù vẫn còn lưu', () => {
    const lists = notebookLists(book(['p003', 'p001', 'p002'], ['p001']), places);
    expect(lists.wantToGo.map((e) => e.place.id)).toEqual(['p003', 'p002']);
    expect(lists.visited.map((e) => e.place.id)).toEqual(['p001']);
  });

  it('đếm quận không trùng', () => {
    const lists = notebookLists(book([], ['p001', 'p002', 'p003']), places);
    expect(lists.stats).toEqual({ visited: 3, total: 4, districts: 2, percent: 75 });
  });

  it('bỏ qua id không có trong danh sách địa điểm', () => {
    const lists = notebookLists(book(['p999', 'p004'], ['p998']), places);
    expect(lists.wantToGo.map((e) => e.place.id)).toEqual(['p004']);
    expect(lists.visited).toEqual([]);
    expect(lists.stats.visited).toBe(0);
    expect(lists.stats.districts).toBe(0);
  });

  it('không có địa điểm nào thì phần trăm là 0', () => {
    expect(notebookLists(book([], []), []).stats.percent).toBe(0);
  });
});

describe('định dạng', () => {
  it('ngày theo giờ Sài Gòn, không theo múi giờ của máy', () => {
    // 20:00 UTC ngày 7 là 03:00 ngày 8 ở Sài Gòn.
    expect(dateLabel('2026-12-07T20:00:00.000Z')).toBe('08/12/2026');
  });

  it('sao và điểm trung bình', () => {
    expect(starText(4)).toBe('★★★★☆');
    expect(starText(9)).toBe('★★★★★');
    expect(averageLabel(4.6)).toBe('4,6');
    expect(averageLabel(5)).toBe('5,0');
  });
});
