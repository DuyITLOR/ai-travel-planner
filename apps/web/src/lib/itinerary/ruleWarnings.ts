import type { RuleWarning } from '@atp/shared';

/**
 * Mã cảnh báo của docs/contract/agent.md mục 4.5: ngày không có dự báo nên luật mưa chưa chạy ở
 * một điểm ngoài trời. Lịch vẫn lưu được, nhưng không được ghi là đã kiểm tra mưa.
 */
export const RAIN_UNCHECKED = 'rain-unchecked';

/** Có điểm nào chưa được kiểm tra mưa không. Mã cảnh báo lạ (tập mở) không tính. */
export function rainUnchecked(warnings: readonly Pick<RuleWarning, 'rule'>[]): boolean {
  return warnings.some((w) => w.rule === RAIN_UNCHECKED);
}

/** Dòng "đạt mọi luật" dưới thông báo xanh: bỏ phần mưa khi luật mưa chưa chạy hết. */
export function checkedRulesLine(warnings: readonly Pick<RuleWarning, 'rule'>[]): string {
  return [
    'Giờ mở cửa',
    'không chồng giờ',
    'đường đi xe máy',
    ...(rainUnchecked(warnings) ? [] : ['mưa ở điểm ngoài trời']),
    'ngân sách',
  ].join(' · ');
}
