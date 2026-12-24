import type { PlaceReportReason } from '@atp/shared';

/** Nhãn của lỗi địa điểm (docs/contract/admin.md mục 4.3): hộp thoại báo sai và trang admin. */
export const PLACE_REPORT_REASON_LABEL: Record<PlaceReportReason, string> = {
  closed: 'Không tồn tại hoặc đã đóng cửa hẳn',
  wrong_address: 'Sai địa chỉ hoặc vị trí trên bản đồ',
  wrong_description: 'Ảnh hoặc mô tả không đúng',
  wrong_price: 'Sai giá',
  wrong_hours: 'Sai giờ mở cửa',
  wrong_route: 'Sai đường đi hoặc thời gian di chuyển',
  too_far: 'Quá xa so với các điểm khác của lịch',
  not_a_good_fit: 'Không hợp với chuyến đi',
  other: 'Lỗi khác',
};
