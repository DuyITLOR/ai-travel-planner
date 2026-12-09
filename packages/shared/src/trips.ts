import { z } from 'zod';
import { Vnd } from './plan';

// Nhóm đi chơi: docs/contract/trips.md, mục 3 và 4.
// Khớp tay với apps/api/src/trips/model.rs; đổi một bên thì đổi bên kia cùng PR.

/** Contract mục 3; cùng số với `NAME_MAX_CHARS` trong apps/api/src/trips/model.rs. */
export const TRIP_NAME_MAX = 80;
/** Contract mục 2 (`trip-full`); cùng số với `MAX_MEMBERS` của api và `private.join_trip`. */
export const TRIP_MAX_MEMBERS = 8;
/** Contract 4.7. Token thật dài 43 ký tự. */
export const INVITE_TOKEN_MAX = 100;

export const TripMember = z
  .object({
    userId: z.string(),
    displayName: z.string(),
    capVnd: Vnd.nullable(),
    isOwner: z.boolean(),
    isMe: z.boolean(),
  })
  .passthrough();
export type TripMember = z.infer<typeof TripMember>;

export const TripInvite = z
  .object({
    token: z.string(),
    /** RFC 3339, UTC. */
    expiresAt: z.string(),
  })
  .passthrough();
export type TripInvite = z.infer<typeof TripInvite>;

/** Response của mọi endpoint `/trips` trừ `GET /trips`. */
export const Trip = z
  .object({
    id: z.string(),
    name: z.string(),
    ownerId: z.string(),
    budgetVnd: Vnd,
    lowestCapVnd: Vnd.nullable(),
    members: z.array(TripMember),
    /** `null` khi link đã hết hạn. */
    invite: TripInvite.nullable(),
    createdAt: z.string(),
  })
  .passthrough();
export type Trip = z.infer<typeof Trip>;

/** Response của `GET /trips`. */
export const TripList = z.object({ trips: z.array(Trip) }).passthrough();
export type TripList = z.infer<typeof TripList>;

/** Số tiền gõ trong form: chuỗi chữ số, đổi ra số nguyên VND. */
const amountText = (message: string) =>
  z
    .string()
    .trim()
    .regex(/^\d{1,16}$/, message)
    .transform(Number)
    .pipe(Vnd.refine(Number.isSafeInteger, message));

/** Form tạo trip (body của `POST /trips` sau khi parse). */
export const NewTripInput = z.object({
  name: z
    .string()
    .trim()
    .min(1, 'Đặt tên cho chuyến đi.')
    .max(TRIP_NAME_MAX, `Tên tối đa ${TRIP_NAME_MAX} ký tự.`),
  budgetVnd: amountText('Tổng ngân sách là số đồng, không âm, không có phần lẻ.'),
});
export type NewTripInput = z.infer<typeof NewTripInput>;

/** Form đặt cap của chính mình; chuỗi rỗng là bỏ cap (`null`). */
export const CapInput = z.object({
  capVnd: z
    .string()
    .trim()
    .transform((v) => (v === '' ? null : v))
    .pipe(amountText('Mức chi tối đa là số đồng, không âm, không có phần lẻ.').nullable()),
});
export type CapInput = z.infer<typeof CapInput>;

export const JoinTripInput = z.object({
  token: z.string().min(1).max(INVITE_TOKEN_MAX),
});
export type JoinTripInput = z.infer<typeof JoinTripInput>;

/** Link mời mà web hiện cho thành viên (contract mục 3, `invite`). */
export function inviteLink(origin: string, token: string): string {
  return `${origin.replace(/\/+$/, '')}/trips/join/${encodeURIComponent(token)}`;
}
