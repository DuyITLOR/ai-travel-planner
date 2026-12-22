import type { ReportReason } from '@atp/shared';

/** Nhãn của lý do báo cáo (docs/contract/companions.md mục 3.5): hộp thoại báo cáo và trang admin. */
export const REPORT_REASON_LABEL: Record<ReportReason, string> = {
  spam: 'Spam, quảng cáo',
  harassment: 'Quấy rối, đe doạ',
  fake_profile: 'Hồ sơ giả mạo',
  inappropriate: 'Nội dung không phù hợp',
  other: 'Lý do khác',
};
