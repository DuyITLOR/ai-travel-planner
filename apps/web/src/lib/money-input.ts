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

/** Chỉ chữ số, hoặc chữ số có dấu chấm đúng từng nhóm 3: dạng `AMOUNT_TEXT` của `@atp/shared`. */
const PLAIN_AMOUNT = /^(\d{1,3}(\.\d{3})+|\d+)$/;

/**
 * Chuỗi ô tiền hiện ra sau một lần sửa. Gõ từng phím: như `groupThousands`. Dán (`pasted`):
 * chỉ chèn dấu chấm khi chuỗi đã là một số tiền hợp lệ; còn lại (`1.500.000,50`, `-500`,
 * `5 triệu`) giữ nguyên để form báo lỗi, thay vì bỏ ký tự lạ và ra một số khác hẳn
 * (`1.500.000,50` thành `150.000.050`).
 */
export function formatAmountInput(raw: string, pasted: boolean): string {
  if (pasted && !PLAIN_AMOUNT.test(raw.trim())) return raw;
  return groupThousands(raw);
}
