import { Notebook, PlaceReviews, Review, Visit } from '@atp/shared';
import { ApiProblem, apiCall as call } from '@/lib/api-server';

// Sổ địa điểm đi qua api Rust (docs/contract/notebook.md). Chỉ chạy trên server: `apiCall` gửi
// kèm access token của phiên Supabase (khách thì không có), api tự kiểm tra token.

export { ApiProblem };

/** Mục 4.1. */
export function fetchNotebook() {
  return call('GET', '/me/notebook', Notebook);
}

/** Mục 4.2: lưu hoặc bỏ lưu; cả hai chiều idempotent, trả 204. */
export function setSavedApi(placeId: string, saved: boolean) {
  return call(saved ? 'PUT' : 'DELETE', `/me/saved-places/${placeId}`, null);
}

/** Mục 4.3. */
export function checkInApi(placeId: string, note: string | null) {
  return call('PUT', `/me/visits/${placeId}`, Visit, { note });
}

/** Mục 4.4. */
export function reviewApi(placeId: string, rating: number, body: string | null) {
  return call('PUT', `/me/visits/${placeId}/review`, Review, { rating, body });
}

/** Mục 4.5: khách đọc được. */
export function fetchPlaceReviews(placeId: string) {
  return call('GET', `/places/${placeId}/reviews`, PlaceReviews);
}
