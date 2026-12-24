import { AGENT_METRICS_HOURS_DEFAULT, AGENT_METRICS_HOURS_MAX } from '@atp/shared';

// Trang phiên lập lịch của admin (docs/contract/admin.md 5.17): đọc `?hours=` và viết số cho người.

const decimal = new Intl.NumberFormat('vi-VN', { maximumFractionDigits: 1 });
const ratio = new Intl.NumberFormat('vi-VN', { maximumFractionDigits: 2 });

/** `?hours=` của trang: 1–168, sai hay thiếu là 24 như api. */
export function parseSessionHours(value: unknown): number {
  if (typeof value !== 'string' || !/^\d{1,3}$/.test(value)) return AGENT_METRICS_HOURS_DEFAULT;
  const n = Number(value);
  return n >= 1 && n <= AGENT_METRICS_HOURS_MAX ? n : AGENT_METRICS_HOURS_DEFAULT;
}

/** Mili giây từ lúc mở tới lúc lưu: "45 giây", "3 phút 12 giây"; chưa lưu là "—". */
export function formatElapsed(ms: number | null): string {
  if (ms === null) return '—';
  const total = Math.round(ms / 1000);
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (minutes === 0) return `${String(seconds)} giây`;
  return seconds === 0
    ? `${String(minutes)} phút`
    : `${String(minutes)} phút ${String(seconds)} giây`;
}

/** Trung vị (giây) của `medianSeconds`; không có phiên nào đã lưu là "—". */
export function formatMedian(seconds: number | null): string {
  return seconds === null ? '—' : `${decimal.format(seconds)} giây`;
}

/** `agentToManual`: "0,47 lần" và câu đọc nhanh; thiếu một trong hai cách là "—". */
export function formatRatio(value: number | null): { value: string; hint: string } {
  if (value === null) return { value: '—', hint: 'Cần ít nhất một phiên đã lưu ở mỗi cách lập' };
  const hint =
    value < 1
      ? `Lập với Agent nhanh hơn tự xếp ${decimal.format((1 - value) * 100)}%`
      : value > 1
        ? `Lập với Agent chậm hơn tự xếp ${decimal.format((value - 1) * 100)}%`
        : 'Hai cách lập nhanh như nhau';
  return { value: `${ratio.format(value)} lần`, hint };
}

/** Nhãn của `mode` (chuỗi mở): mã lạ hiện nguyên. */
export function modeLabel(mode: string | null): string {
  if (mode === 'agent') return 'Agent';
  if (mode === 'manual') return 'Tự xếp';
  return mode ?? 'Chưa lưu';
}
