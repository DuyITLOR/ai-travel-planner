import type { Metadata } from 'next';
import { fetchItineraries } from '@/lib/itinerary/saved';
import { listPlannerPlaces } from '@/lib/places/queries';
import { fetchTravelProfile } from '@/lib/profile/api';
import { listTrips } from '@/lib/trips/api';
import { groupOptions, pickGroup } from '@/lib/trips/groups';
import { getWeather, saigonToday } from '@/lib/weather';
import type { RainDay } from './ItineraryForm';
import { ItineraryWizard } from './ItineraryWizard';

export const metadata: Metadata = { title: 'Lịch trình · AI Travel Planner' };

// Cần đăng nhập: `/itinerary` nằm trong PROTECTED_PREFIXES, middleware chuyển về trang đăng nhập.
// Dự báo, sở thích và các lịch đã lưu đọc ở server qua api Rust; cái nào lỗi thì form vẫn hiện, chỉ
// thiếu phần đó. Danh sách địa điểm (cho màn xếp thủ công) đọc từ bảng công khai `places`.
// `?trip=<id>` (mở từ trang nhóm) chọn sẵn nhóm ở ô "Lưu vào".
export default async function ItineraryPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const [weather, profile, places, saved, trips, query] = await Promise.all([
    getWeather(),
    fetchTravelProfile().catch(() => null),
    listPlannerPlaces().catch(() => []),
    fetchItineraries().catch(() => []),
    listTrips()
      .then((list) => list.trips)
      .catch(() => []),
    searchParams,
  ]);
  const groups = groupOptions(trips);
  const rainDays: RainDay[] = (weather?.days ?? [])
    .filter((d) => d.rainy)
    .map((d) => ({ day: d.day, rainProbabilityMax: d.rainProbabilityMax }));

  return (
    <ItineraryWizard
      today={saigonToday()}
      rainDays={rainDays}
      profileInterests={profile?.interests ?? []}
      places={places}
      saved={saved}
      groups={groups}
      initialTripId={pickGroup(groups, query.trip)}
    />
  );
}
