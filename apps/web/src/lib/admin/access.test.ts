import { describe, expect, it } from 'vitest';
import { READ_ONLY_NOTE, adminAccess, canChange } from './access';

describe('quyền khu quản trị (admin.md giới thiệu, mục 5)', () => {
  it('admin đọc và đổi được, có hay không có isObserver', () => {
    for (const me of [
      { isAdmin: true, isObserver: false },
      { isAdmin: true, isObserver: true },
      { isAdmin: true },
    ]) {
      expect(adminAccess(me)).toBe('admin');
      expect(canChange(adminAccess(me))).toBe(true);
    }
  });

  it('observer vào được nhưng không đổi được gì', () => {
    const access = adminAccess({ isAdmin: false, isObserver: true });
    expect(access).toBe('observer');
    expect(canChange(access)).toBe(false);
    expect(READ_ONLY_NOTE).toContain('Chỉ xem (observer)');
  });

  it('người thường, chưa có hồ sơ hay không đọc được /me: không vào', () => {
    for (const me of [{ isAdmin: false, isObserver: false }, { isAdmin: false }, null, undefined]) {
      expect(adminAccess(me)).toBeNull();
      expect(canChange(adminAccess(me))).toBe(false);
    }
  });
});
