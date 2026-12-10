// Ô nhập số tiền hiện dấu chấm phân cách hàng nghìn kiểu Việt Nam trong lúc gõ (`20.000.000`).
// Form gửi đúng chuỗi đang hiện; schema trong `@atp/shared` (trips.ts) nhận cả hai dạng.

/** Giữ lại chữ số, bỏ số 0 thừa ở đầu, rồi chèn dấu chấm mỗi 3 chữ số từ phải sang. */
export function groupThousands(text: string): string {
  const digits = text.replace(/\D/g, '').replace(/^0+(?=\d)/, '');
  return digits.replace(/\B(?=(\d{3})+(?!\d))/g, '.');
}

/** Số chữ số đứng trước vị trí `caret` trong `text`. */
export function digitsBefore(text: string, caret: number): number {
  return text.slice(0, caret).replace(/\D/g, '').length;
}

/**
 * Vị trí con trỏ trong `formatted` ngay sau chữ số thứ `count`, để con trỏ không nhảy về cuối
 * khi dấu chấm được chèn hay bỏ đi giữa chừng.
 */
export function caretAfterDigits(formatted: string, count: number): number {
  if (count <= 0) return 0;
  let seen = 0;
  for (let i = 0; i < formatted.length; i++) {
    if (/\d/.test(formatted.charAt(i))) seen++;
    if (seen === count) return i + 1;
  }
  return formatted.length;
}
