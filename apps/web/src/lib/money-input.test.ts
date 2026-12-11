import { describe, expect, it } from 'vitest';
import { caretAfterDigits, digitsBefore, formatAmountInput, groupThousands } from './money-input';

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

describe('dán vào ô tiền: không tự đổi số', () => {
  it.each([
    ['1.500.000,50', '1.500.000,50'],
    ['1500000.50', '1500000.50'],
    ['1500000,5', '1500000,5'],
    ['-500', '-500'],
    ['5 triệu', '5 triệu'],
  ])('dán %j thì giữ nguyên %j để form báo lỗi', (input, expected) => {
    expect(formatAmountInput(input, true)).toBe(expected);
  });

  it.each([
    ['1500000', '1.500.000'],
    ['1.500.000', '1.500.000'],
    [' 2000 ', '2.000'],
  ])('dán số hợp lệ %j thì chèn dấu chấm: %j', (input, expected) => {
    expect(formatAmountInput(input, true)).toBe(expected);
  });

  it('gõ từng phím vẫn bỏ ký tự không phải số như trước', () => {
    expect(formatAmountInput('12a3', false)).toBe('123');
    expect(formatAmountInput('20.000.00', false)).toBe('2.000.000');
  });
});
