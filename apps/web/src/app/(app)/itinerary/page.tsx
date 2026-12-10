import type { Metadata } from 'next';
import { fetchItineraries } from '@/lib/itinerary/saved';
import { listPlannerPlaces } from '@/lib/places/queries';
import { fetchTravelProfile } from '@/lib/profile/api';
import { getWeather, saigonToday } from '@/lib/weather';
import type { RainDay } from './ItineraryForm';
import { ItineraryWizard } from './ItineraryWizard';

export const metadata: Metadata = { title: 'Lịch trình · AI Travel Planner' };

// Cần đăng nhập: `/itinerary` nằm trong PROTECTED_PREFIXES, middleware chuyển về trang đăng nhập.
// Dự báo, sở thích và các lịch đã lưu đọc ở server qua api Rust; cái nào lỗi thì form vẫn hiện, chỉ
// thiếu phần đó. Danh sách địa điểm (cho màn xếp thủ công) đọc từ bảng công khai `places`.
export default async function ItineraryPage() {
  const [weather, profile, places, saved] = await Promise.all([
    getWeather(),
    fetchTravelProfile().catch(() => null),
    listPlannerPlaces().catch(() => []),
    fetchItineraries().catch(() => []),
  ]);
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
    />
  );
}
