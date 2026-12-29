// Phần tính toán để vẽ trang /messages: nhãn ngày giờ.

const partsFormat = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Asia/Ho_Chi_Minh',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

function saigon(at: Date) {
  const p = new Map(partsFormat.formatToParts(at).map((x) => [x.type, x.value]));
  const year = p.get('year') ?? '';
  const dayMonth = `${p.get('day')}-${p.get('month')}`;
  return {
    year,
    dayMonth,
    date: `${dayMonth}-${year}`,
    time: `${p.get('hour')}:${p.get('minute')}`,
  };
}

/** "Hôm nay", "24-12", hoặc "24-12-2025" khi khác năm; theo giờ Việt Nam. */
export function dayLabel(createdAt: string, now: Date): string {
  const at = saigon(new Date(createdAt));
  const today = saigon(now);
  if (at.date === today.date) return 'Hôm nay';
  return at.year === today.year ? at.dayMonth : at.date;
}

/** Nhãn thời gian ở danh sách: giờ của tin hôm nay, ngày của tin cũ hơn. */
export function inboxTime(createdAt: string, now: Date): string {
  const day = dayLabel(createdAt, now);
  return day === 'Hôm nay' ? saigon(new Date(createdAt)).time : day;
}
