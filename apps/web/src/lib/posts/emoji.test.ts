import { describe, expect, it } from 'vitest';
import { EMOJI_GROUPS, insertEmoji } from './emoji';

describe('insertEmoji', () => {
  it('chèn tại con trỏ và đặt con trỏ ngay sau emoji', () => {
    expect(insertEmoji('Ăn phở', 3, 3, '🍜', 100)).toEqual({ text: 'Ăn 🍜phở', caret: 5 });
  });

  it('thay đoạn đang chọn', () => {
    expect(insertEmoji('trời nắng', 5, 9, '☀️', 100)).toEqual({ text: 'trời ☀️', caret: 7 });
  });

  it('vị trí ngoài chuỗi thì chèn ở cuối', () => {
    expect(insertEmoji('abc', 99, 99, '✨', 100)).toEqual({ text: 'abc✨', caret: 4 });
  });

  it('không chèn khi vượt giới hạn ký tự, đếm như maxLength (UTF-16)', () => {
    expect(insertEmoji('ab', 2, 2, '😀', 3)).toBeNull();
    expect(insertEmoji('ab', 2, 2, '😀', 4)).toEqual({ text: 'ab😀', caret: 4 });
  });
});

describe('EMOJI_GROUPS', () => {
  it('không có emoji trùng', () => {
    const all = EMOJI_GROUPS.flatMap((g) => g.emojis);
    expect(new Set(all).size).toBe(all.length);
  });
});
