import { describe, expect, it } from 'vitest';
import { dayLabel, inboxTime } from './view';

const NOW = new Date('2026-12-28T10:00:00Z');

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
