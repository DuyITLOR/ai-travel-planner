import type { Metadata } from 'next';
import { notFound } from 'next/navigation';
import { fetchItinerary } from '@/lib/itinerary/saved';
import { listPlannerPlaces } from '@/lib/places/queries';
import { SavedItinerary } from './SavedItinerary';

export const metadata: Metadata = { title: 'Lịch đã lưu · AI Travel Planner' };

// Một lịch đã lưu (docs/contract/itineraries.md 4.4). Cần đăng nhập: `/itinerary` nằm trong
// PROTECTED_PREFIXES. Lịch không có, hay là của người khác, đều là 404.
export default async function SavedItineraryPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const [itinerary, places] = await Promise.all([
    fetchItinerary(id),
    // Chỉ cần khi bấm "Chỉnh sửa"; đọc lỗi thì vẫn xem được lịch.
    listPlannerPlaces().catch(() => []),
  ]);
  if (!itinerary) notFound();
  return <SavedItinerary initial={itinerary} places={places} />;
}
