import { describe, expect, it } from 'vitest';
import { currentPublic, visibleState } from './visible-state';

describe('visibleState', () => {
  it('tắt công khai: ẩn gợi ý ngay dù trang còn rows cũ', () => {
    expect(visibleState('ok', false)).toBe('not-public');
  });

  it('đang bật: giữ trạng thái của trang', () => {
    expect(visibleState('ok', true)).toBe('ok');
    expect(visibleState('not-public', true)).toBe('not-public');
  });

  it('chưa có hồ sơ du lịch thì công tắc không đổi được gì', () => {
    expect(visibleState('needs-travel-profile', true)).toBe('needs-travel-profile');
    expect(visibleState('needs-travel-profile', false)).toBe('needs-travel-profile');
  });
});

describe('currentPublic', () => {
  it('chưa lưu lần nào thì theo trang', () => {
    expect(currentPublic(true, undefined)).toBe(true);
    expect(currentPublic(false, undefined)).toBe(false);
  });

  it('đã lưu thì theo giá trị đã lưu, kể cả khi trang chưa tải lại', () => {
    expect(currentPublic(true, false)).toBe(false);
    expect(currentPublic(false, true)).toBe(true);
  });
});
