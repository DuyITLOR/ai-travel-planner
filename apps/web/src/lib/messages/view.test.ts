import type { DirectMessage } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import { dayLabel, inboxTime, matchesName, messageRows, preview } from './view';

const NOW = new Date('2026-12-28T10:00:00Z');

const text = (id: number, createdAt: string, isMine = false): DirectMessage => ({
  id,
  kind: 'text',
  isMine,
  senderId: '0b7e1d2c-1111-4222-8333-944455556666',
  body: `tin ${id}`,
  tripInvite: null,
  createdAt,
});

describe('dayLabel, inboxTime', () => {
  it('tính ngày theo giờ Việt Nam, không theo UTC', () => {
    // 17:30Z ngày 27 đã là 00:30 ngày 28 ở Việt Nam.
    expect(dayLabel('2026-12-27T17:30:00.000Z', NOW)).toBe('Hôm nay');
    expect(inboxTime('2026-12-27T17:30:00.000Z', NOW)).toBe('00:30');
    expect(inboxTime('2026-12-27T16:59:00.000Z', NOW)).toBe('27-12');
  });

  it('khác năm thì kèm năm', () => {
    expect(inboxTime('2025-12-28T03:00:00.000Z', NOW)).toBe('28-12-2025');
  });
});

describe('matchesName', () => {
  it('không phân biệt dấu và chữ hoa', () => {
    expect(matchesName('Tuấn Kiệt', ' tuan ki')).toBe(true);
    expect(matchesName('Đạt', 'dat')).toBe(true);
    expect(matchesName('Dat', 'đạt')).toBe(true);
    expect(matchesName('Tuấn Kiệt', 'ha')).toBe(false);
    expect(matchesName('Tuấn Kiệt', '')).toBe(true);
  });
});

describe('preview', () => {
  it('ghi rõ tin của mình và lời mời', () => {
    expect(preview(text(1, '2026-12-28T03:00:00.000Z', true))).toBe('Bạn: tin 1');
    expect(preview(text(1, '2026-12-28T03:00:00.000Z'))).toBe('tin 1');
  });
});

describe('messageRows', () => {
  it('gom tin cùng người, cùng phút; ngắt khi đổi người, đổi phút hay đổi ngày', () => {
    const rows = messageRows(
      [
        text(1, '2026-12-20T08:44:01.000Z', true),
        text(2, '2026-12-20T08:44:50.000Z', true),
        text(3, '2026-12-20T08:44:55.000Z'),
        text(4, '2026-12-20T08:45:00.000Z'),
        text(5, '2026-12-28T08:45:00.000Z'),
      ],
      NOW,
    );
    expect(rows.map((r) => [r.message.id, r.day, r.time, r.first, r.last])).toEqual([
      [1, '20-12', '15:44', true, false],
      [2, null, '15:44', false, true],
      [3, null, '15:44', true, true],
      [4, null, '15:45', true, true],
      [5, 'Hôm nay', '15:45', true, true],
    ]);
  });

  it('không có tin thì không có hàng', () => {
    expect(messageRows([], NOW)).toEqual([]);
  });
});
