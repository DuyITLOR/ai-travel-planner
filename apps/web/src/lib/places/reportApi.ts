import { PlaceReport, type PlaceReportInput } from '@atp/shared';
import { ApiProblem, apiCall } from '@/lib/api-server';

// Chỉ chạy trên server: `apiCall` gửi kèm access token của phiên Supabase.

export { ApiProblem };

/** Báo sai thông tin một địa điểm (docs/contract/admin.md mục 4.3); `itineraryId` khi báo từ
 * một lịch đã lưu. */
export function reportPlaceApi({ placeId, reason, detail, itineraryId }: PlaceReportInput) {
  return apiCall('POST', `/places/${encodeURIComponent(placeId)}/reports`, PlaceReport, {
    reason,
    detail,
    ...(itineraryId ? { itineraryId } : {}),
  });
}
