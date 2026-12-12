import type { Metadata } from 'next';
import { notFound } from 'next/navigation';
import { fetchItinerary } from '@/lib/itinerary/saved';
import { listPlannerPlaces } from '@/lib/places/queries';
import { listTrips } from '@/lib/trips/api';
import { groupOptions } from '@/lib/trips/groups';
import { SavedItinerary } from './SavedItinerary';

export const metadata: Metadata = { title: 'Lịch đã lưu · AI Travel Planner' };

// Một lịch đã lưu (docs/contract/itineraries.md 4.4). Cần đăng nhập: `/itinerary` nằm trong
// PROTECTED_PREFIXES. Lịch không có, hay là của người khác và không ở nhóm nào của mình, đều là
// 404. Lịch của nhóm thì mọi thành viên xem được; chỉ người lưu sửa và xoá.
export default async function SavedItineraryPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const [itinerary, places, trips] = await Promise.all([
    fetchItinerary(id),
    // Chỉ cần khi bấm "Chỉnh sửa"; đọc lỗi thì vẫn xem được lịch.
    listPlannerPlaces().catch(() => []),
    listTrips()
      .then((list) => list.trips)
      .catch(() => []),
  ]);
  if (!itinerary) notFound();
  return <SavedItinerary initial={itinerary} places={places} groups={groupOptions(trips)} />;
}
