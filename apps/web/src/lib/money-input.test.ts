import { describe, expect, it } from 'vitest';
import { caretAfterDigits, digitsBefore, groupThousands } from './money-input';

describe('groupThousands', () => {
  it.each([
    ['20000000', '20.000.000'],
    ['20.000.000', '20.000.000'],
    ['1000', '1.000'],
    ['999', '999'],
    ['0', '0'],
    ['000123', '123'],
    ['', ''],
    ['12a3 4', '1.234'],
    ['1,5', '15'],
  ])('%j → %j', (input, expected) => {
    expect(groupThousands(input)).toBe(expected);
  });
});

describe('con trỏ không nhảy khi dấu chấm thay đổi', () => {
  it('gõ thêm một chữ số ở giữa', () => {
    // "1.000" → người dùng gõ "5" sau chữ số 1 → "15.000" (thô: "15.000" thành "15000").
    const raw = '15.000';
    const caret = 2;
    const formatted = groupThousands(raw);
    expect(formatted).toBe('15.000');
    expect(caretAfterDigits(formatted, digitsBefore(raw, caret))).toBe(2);
  });

  it('dấu chấm mới xuất hiện phía trước con trỏ', () => {
    // "999" → gõ "9" ở cuối → "9999" hiện thành "9.999", con trỏ vẫn ở cuối.
    const formatted = groupThousands('9999');
    expect(caretAfterDigits(formatted, digitsBefore('9999', 4))).toBe(formatted.length);
  });

  it('xoá hết thì con trỏ ở đầu', () => {
    expect(caretAfterDigits('', 0)).toBe(0);
  });
});
