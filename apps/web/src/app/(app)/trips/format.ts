const money = new Intl.NumberFormat('vi-VN');

/** Tiền là số nguyên VND, hiện kiểu `4.000.000đ`. */
export function vnd(amount: number): string {
  return `${money.format(amount)}đ`;
}

const when = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  hour: '2-digit',
  minute: '2-digit',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

/** Thời điểm UTC của api (RFC 3339), hiện theo giờ Việt Nam. */
export function vnTime(iso: string): string {
  return when.format(new Date(iso));
}
