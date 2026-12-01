/** "vừa xong", "5 phút trước", "2 giờ trước", "Hôm qua", "3 ngày trước", rồi ngày tháng. */
export function timeAgo(iso: string, now: Date = new Date()): string {
  const then = new Date(iso);
  const sec = Math.max(0, Math.floor((now.getTime() - then.getTime()) / 1000));
  if (sec < 60) return 'vừa xong';
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min} phút trước`;
  const hours = Math.floor(min / 60);
  if (hours < 24) return `${hours} giờ trước`;
  const days = Math.floor(hours / 24);
  if (days === 1) return 'Hôm qua';
  if (days < 7) return `${days} ngày trước`;
  return then.toLocaleDateString('vi-VN', {
    timeZone: 'Asia/Ho_Chi_Minh',
    day: 'numeric',
    month: 'numeric',
    year: then.getFullYear() === now.getFullYear() ? undefined : 'numeric',
  });
}

/** Chữ cái đầu cho avatar: "Nguyễn Thành Dâng" → "N", "Phở Hoà Pasteur" (doanh nghiệp) → "PH". */
export function initials(name: string, business = false): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return '?';
  const first = (w: string) => [...w][0]?.toUpperCase() ?? '';
  return business ? words.slice(0, 2).map(first).join('') : first(words[0] ?? '');
}
