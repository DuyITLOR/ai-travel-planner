import { describe, expect, it } from 'vitest';
import { readSearch } from './search';

describe('readSearch', () => {
  it('thiếu, trống hay chỉ khoảng trắng là không tìm và không lỗi', () => {
    for (const raw of [undefined, '', '  ', ['abc', '']]) {
      expect(readSearch(raw), JSON.stringify(raw)).toEqual({ q: '', active: false, error: null });
    }
  });

  it('q hợp lệ thì tìm; lặp lại thì lấy giá trị cuối', () => {
    expect(readSearch(' Tuấn ')).toEqual({ q: 'Tuấn', active: true, error: null });
    expect(readSearch(['abc', 'kiệt'])).toEqual({ q: 'kiệt', active: true, error: null });
  });

  it('q sai luật thì không tìm, giữ chữ đã gõ và có câu báo lỗi', () => {
    for (const q of ['a', 'a'.repeat(41)]) {
      expect(readSearch(q)).toEqual({ q, active: false, error: 'Gõ từ 2 đến 40 ký tự.' });
    }
    expect(readSearch('a\u0000b')).toEqual({
      q: 'a\u0000b',
      active: false,
      error: 'Tên cần tìm có ký tự không hợp lệ.',
    });
  });
});
