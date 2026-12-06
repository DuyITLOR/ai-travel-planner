import { TravelProfile, type TravelProfileInput } from '@atp/shared';
import { apiCall } from '@/lib/api-server';

// Hồ sơ du lịch đi qua api Rust (docs/contract/travel-profile.md). Chỉ chạy trên server.

const ENDPOINT = '/me/travel-profile';

/** Hồ sơ của người đang đăng nhập; rỗng (`updatedAt: null`) khi chưa lưu lần nào. */
export function fetchTravelProfile() {
  return apiCall('GET', ENDPOINT, TravelProfile);
}

/** Thay toàn bộ hồ sơ; trả về bản vừa lưu. */
export function putTravelProfile(input: TravelProfileInput) {
  return apiCall('PUT', ENDPOINT, TravelProfile, input);
}
