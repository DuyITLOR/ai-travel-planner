/** Kích thước một vùng cuộn, đúng ba thuộc tính của `HTMLElement` mà phép tính cần. */
export type ScrollBox = Pick<HTMLElement, 'scrollHeight' | 'scrollTop' | 'clientHeight'>;

/**
 * Người đọc đang ở cuối khung chat (cách đáy không quá `threshold` px), nên tin mới được phép
 * kéo khung xuống. Nội dung ngắn hơn khung cũng tính là ở cuối.
 */
export function isNearBottom(el: ScrollBox, threshold: number): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= threshold;
}
