import { z } from 'zod';
import { ITINERARY_STOPS_MAX } from './itinerary';

/** Số id tối đa của `places` (docs/contract/directions.md mục 4.1); là số điểm tối đa của một
 * ngày, `ITINERARY_STOPS_MAX`. Cùng `MAX_PLACES` trong apps/api/src/directions/mod.rs. */
export const DIRECTIONS_PLACES_MAX = ITINERARY_STOPS_MAX;

/** Số điểm tối đa của `coordinates` (mục 3); cùng `MAX_POINTS` trong apps/api/src/directions/mod.rs. */
export const DIRECTIONS_POINTS_MAX = 5000;

/** Mục 2 của contract: mọi `type` lỗi, status và title của nó. */
export const DIRECTIONS_PROBLEMS = {
  validation: { status: 400, title: 'Invalid request' },
  unauthenticated: { status: 401, title: 'Authentication required' },
  'place-not-found': { status: 404, title: 'Place not found' },
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  internal: { status: 500, title: 'Internal error' },
  'database-unavailable': { status: 503, title: 'Database unavailable' },
  'directions-unavailable': { status: 503, title: 'Directions unavailable' },
} as const satisfies Record<string, { status: number; title: string }>;
export type DirectionsProblemSlug = keyof typeof DIRECTIONS_PROBLEMS;

/** Một cặp `[lon, lat]`, thứ tự GeoJSON. */
const LonLat = z.tuple([z.number().min(-180).max(180), z.number().min(-90).max(90)]);

/** `GET /directions` (docs/contract/directions.md mục 3); khớp `DirectionsView`. */
export const Directions = z
  .object({
    places: z.array(z.string()),
    distanceM: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER),
    durationS: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER),
    coordinates: z.array(LonLat).min(2).max(DIRECTIONS_POINTS_MAX),
  })
  .passthrough();
export type Directions = z.infer<typeof Directions>;
