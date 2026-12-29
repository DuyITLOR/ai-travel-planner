import type { DirectMessage } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import { dayLabel, inboxTime, matchesName, preview } from './view';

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
