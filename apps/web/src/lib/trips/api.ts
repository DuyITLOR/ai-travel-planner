import { ItineraryList, Trip, TripList } from '@atp/shared';
import { apiCall } from '@/lib/api-server';

// Nhóm đi chơi qua api Rust (docs/contract/trips.md). Chỉ chạy trên server.

export function listTrips() {
  return apiCall('GET', '/trips', TripList);
}

export function getTrip(tripId: string) {
  return apiCall('GET', `/trips/${encodeURIComponent(tripId)}`, Trip);
}

export function createTrip(input: { name: string; budgetVnd: number }) {
  return apiCall('POST', '/trips', Trip, input);
}

/** Chỉ người tạo (4.4). */
export function updateTrip(tripId: string, patch: { name?: string; budgetVnd?: number }) {
  return apiCall('PATCH', `/trips/${encodeURIComponent(tripId)}`, Trip, patch);
}

/** Cap của chính người gọi (4.5): `userId` phải là người đang đăng nhập. */
export function setMyCap(tripId: string, userId: string, capVnd: number | null) {
  const path = `/trips/${encodeURIComponent(tripId)}/members/${encodeURIComponent(userId)}/cap`;
  return apiCall('PUT', path, Trip, { capVnd });
}

/** Link mời mới, link cũ hết dùng (4.6). Chỉ người tạo. */
export function newInvite(tripId: string) {
  return apiCall('POST', `/trips/${encodeURIComponent(tripId)}/invite`, Trip);
}

/** Các lịch thành viên đã lưu vào nhóm (docs/contract/itineraries.md 4.7). */
export function listTripItineraries(tripId: string) {
  return apiCall('GET', `/trips/${encodeURIComponent(tripId)}/itineraries`, ItineraryList);
}

export function joinTrip(token: string) {
  return apiCall('POST', '/trips/join', Trip, { token });
}

function memberPath(tripId: string, userId: string) {
  return `/trips/${encodeURIComponent(tripId)}/members/${encodeURIComponent(userId)}`;
}

/** Rời nhóm (4.8): `userId` là người đang đăng nhập. `204`, lịch của mình trong nhóm bị xoá. */
export function leaveTrip(tripId: string, userId: string) {
  return apiCall('DELETE', memberPath(tripId, userId), null);
}

/** Mời một thành viên khác ra (4.8). Chỉ người tạo; trả nhóm sau khi người đó ra. */
export function removeMember(tripId: string, userId: string) {
  return apiCall('DELETE', memberPath(tripId, userId), Trip);
}

/** Chuyển quyền người tạo cho một thành viên (4.9). Chỉ người tạo. */
export function transferTrip(tripId: string, userId: string) {
  return apiCall('PUT', `/trips/${encodeURIComponent(tripId)}/owner`, Trip, { userId });
}

/** Xoá nhóm cùng mọi lịch của nhóm (4.10). Chỉ người tạo. `204`. */
export function deleteTrip(tripId: string) {
  return apiCall('DELETE', `/trips/${encodeURIComponent(tripId)}`, null);
}
