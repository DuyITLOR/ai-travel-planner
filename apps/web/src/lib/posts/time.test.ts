import { describe, expect, it } from 'vitest';
import { initials, timeAgo } from './time';

describe('timeAgo', () => {
  const now = new Date('2026-12-01T10:00:00Z');
  const ago = (ms: number) => new Date(now.getTime() - ms).toISOString();

  it('các mốc thời gian', () => {
    expect(timeAgo(ago(30_000), now)).toBe('vừa xong');
    expect(timeAgo(ago(5 * 60_000), now)).toBe('5 phút trước');
    expect(timeAgo(ago(2 * 3_600_000), now)).toBe('2 giờ trước');
    expect(timeAgo(ago(30 * 3_600_000), now)).toBe('Hôm qua');
    expect(timeAgo(ago(3 * 86_400_000), now)).toBe('3 ngày trước');
    expect(timeAgo('2026-11-02T10:00:00Z', now)).toBe('2/11');
  });

  it('giờ trong tương lai (lệch đồng hồ) coi như vừa xong', () => {
    expect(timeAgo(ago(-5000), now)).toBe('vừa xong');
  });
});

describe('initials', () => {
  it('người dùng lấy một chữ, doanh nghiệp lấy hai', () => {
    expect(initials('Nguyễn Thành Dâng')).toBe('N');
    expect(initials('Phở Hoà Pasteur', true)).toBe('PH');
    expect(initials('  ')).toBe('?');
  });
});
