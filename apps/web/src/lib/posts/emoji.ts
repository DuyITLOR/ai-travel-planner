// Bảng emoji của ô soạn bài (Cộng đồng). Danh sách tự chọn theo chủ đề du lịch, không cần
// thư viện: mỗi emoji là chuỗi Unicode bình thường, đi cùng nội dung bài như mọi ký tự khác.

export const EMOJI_GROUPS: readonly { label: string; emojis: readonly string[] }[] = [
  {
    label: 'Cảm xúc',
    emojis: [
      '😀',
      '😄',
      '😍',
      '🥰',
      '😎',
      '🤩',
      '😋',
      '😂',
      '🥹',
      '😴',
      '🤔',
      '😮',
      '😢',
      '😡',
      '👍',
      '👏',
      '🙏',
      '❤️',
    ],
  },
  {
    label: 'Ăn uống',
    emojis: [
      '🍜',
      '🍲',
      '🥖',
      '🍚',
      '🍤',
      '🦐',
      '🦀',
      '🍢',
      '🍧',
      '🍦',
      '🥭',
      '🍉',
      '☕',
      '🧋',
      '🍹',
      '🍺',
    ],
  },
  {
    label: 'Đi chơi',
    emojis: [
      '📍',
      '🗺️',
      '🧳',
      '🎒',
      '📸',
      '🛵',
      '🚌',
      '🚕',
      '✈️',
      '⛴️',
      '🏛️',
      '⛩️',
      '🛍️',
      '🎡',
      '🎶',
      '🎉',
    ],
  },
  {
    label: 'Trời đất',
    emojis: ['☀️', '🌤️', '🌧️', '⛈️', '🌙', '⭐', '🌊', '🏖️', '⛰️', '🌳', '🌸', '🌻', '🔥', '✨'],
  },
];

/**
 * Chèn `emoji` vào `text` thay cho đoạn đang chọn `[start, end)`. Không chèn nếu vượt `max` ký tự
 * (đếm như thuộc tính `maxLength` của textarea: theo đơn vị UTF-16). Trả về chữ mới và vị trí con
 * trỏ ngay sau emoji, hoặc `null` khi không còn chỗ.
 */
export function insertEmoji(
  text: string,
  start: number,
  end: number,
  emoji: string,
  max: number,
): { text: string; caret: number } | null {
  const from = Math.max(0, Math.min(start, text.length));
  const to = Math.max(from, Math.min(end, text.length));
  const next = text.slice(0, from) + emoji + text.slice(to);
  if (next.length > max) return null;
  return { text: next, caret: from + emoji.length };
}
