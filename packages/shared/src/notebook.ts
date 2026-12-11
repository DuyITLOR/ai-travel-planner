import { z } from 'zod';
import { PostAuthor } from './posts';

// Sổ địa điểm: docs/contract/notebook.md. Khớp tay với apps/api/src/notebook/model.rs.

/** Ghi chú check-in tối đa (mục 4.3; cũng là check của `place_visits.note` trong migration). */
export const VISIT_NOTE_MAX = 200;
/** Nhận xét tối đa (mục 4.4; cũng là check của `place_reviews.body` trong migration). */
export const REVIEW_BODY_MAX = 500;

const PlaceId = z.string().regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.');

const optionalText = (max: number, tooLong: string) =>
  z
    .string()
    .trim()
    .max(max, tooLong)
    .nullable()
    .transform((v) => (v ? v : null));

// ---------- Form web gửi ----------

/** Body của `PUT /me/visits/{placeId}` (mục 4.3), cùng id địa điểm của form. */
export const CheckInInput = z.object({
  placeId: PlaceId,
  note: optionalText(VISIT_NOTE_MAX, `Ghi chú tối đa ${VISIT_NOTE_MAX} ký tự.`),
});
export type CheckInInput = z.infer<typeof CheckInInput>;

/** Body của `PUT /me/visits/{placeId}/review` (mục 4.4), cùng id địa điểm của form. */
export const ReviewInput = z.object({
  placeId: PlaceId,
  rating: z.coerce
    .number({ invalid_type_error: 'Chọn số sao từ 1 đến 5.' })
    .int('Chọn số sao từ 1 đến 5.')
    .min(1, 'Chọn số sao từ 1 đến 5.')
    .max(5, 'Chọn số sao từ 1 đến 5.'),
  body: optionalText(REVIEW_BODY_MAX, `Nhận xét tối đa ${REVIEW_BODY_MAX} ký tự.`),
});
export type ReviewInput = z.infer<typeof ReviewInput>;

// ---------- Response của api (mục 3) ----------

const Rating = z.number().int().min(1).max(5);

/** Mục 3.1. */
export const SavedPlace = z
  .object({
    placeId: z.string(),
    savedAt: z.string(),
  })
  .passthrough();
export type SavedPlace = z.infer<typeof SavedPlace>;

/** Mục 3.3. */
export const Review = z
  .object({
    rating: Rating,
    body: z.string().nullable(),
    updatedAt: z.string(),
  })
  .passthrough();
export type Review = z.infer<typeof Review>;

/** Mục 3.2. */
export const Visit = z
  .object({
    placeId: z.string(),
    visitedAt: z.string(),
    note: z.string().nullable(),
    review: Review.nullable(),
  })
  .passthrough();
export type Visit = z.infer<typeof Visit>;

/** `GET /me/notebook` (mục 4.1). */
export const Notebook = z
  .object({
    saved: z.array(SavedPlace),
    visits: z.array(Visit),
  })
  .passthrough();
export type Notebook = z.infer<typeof Notebook>;

/** Một phần tử của `reviews` (mục 3.4). */
export const PublicReview = Review.extend({ author: PostAuthor });
export type PublicReview = z.infer<typeof PublicReview>;

/** `GET /places/{placeId}/reviews` (mục 3.4). `average` đã làm tròn 1 chữ số ở server. */
export const PlaceReviews = z
  .object({
    average: z.number().min(1).max(5).nullable(),
    count: z.number().int().min(0),
    reviews: z.array(PublicReview),
  })
  .passthrough();
export type PlaceReviews = z.infer<typeof PlaceReviews>;
