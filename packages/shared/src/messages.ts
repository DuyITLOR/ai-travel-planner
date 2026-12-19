import { z } from 'zod';

// Nhắn tin 1-1: docs/contract/messages.md. Khớp tay với apps/api/src/messages/model.rs.
// Tên có tiền tố `Direct` vì `Conversation` và `TripInvite` đã là schema của Agent và của trips.

/** Mục 4.3 `body`, tính theo điểm mã Unicode; cùng số với `BODY_MAX_CHARS` của api và check của migration. */
export const DIRECT_MESSAGE_MAX = 1000;
/** Mục 4.1, 4.2: số cuộc trò chuyện và số tin mỗi trang. */
export const DIRECT_PAGE_SIZE = 50;

/** Mục 4.3: ký tự điều khiển (Unicode Cc) ngoài xuống dòng bị api từ chối. */
function hasForbiddenControl(s: string): boolean {
  return [...s].some((ch) => {
    const c = ch.charCodeAt(0);
    return (c < 0x20 && ch !== '\n') || (c >= 0x7f && c <= 0x9f);
  });
}

const MessageId = z.number().int().min(1).max(Number.MAX_SAFE_INTEGER);

// ---------- Form web gửi ----------

/** Người được nhắn: UUID có gạch, như `{userId}` của mục 1. */
export const DirectUserId = z.string().uuid('Người dùng không hợp lệ.');

/** Body của `POST /messages/{userId}` (mục 4.3), cùng người nhận của form. */
export const DirectMessageInput = z.object({
  userId: DirectUserId,
  // Textarea gửi xuống dòng dạng CRLF; api chỉ nhận `\n`.
  body: z
    .string()
    .transform((s) => s.replace(/\r\n?/g, '\n'))
    .pipe(
      z
        .string()
        .trim()
        .min(1, 'Nhập tin nhắn.')
        .refine(
          (s) => [...s].length <= DIRECT_MESSAGE_MAX,
          `Tin nhắn tối đa ${DIRECT_MESSAGE_MAX} ký tự.`,
        )
        .refine((s) => !hasForbiddenControl(s), 'Tin nhắn có ký tự không hợp lệ.'),
    ),
});
export type DirectMessageInput = z.infer<typeof DirectMessageInput>;

/** Body của `POST /messages/{userId}/trip-invite` (mục 4.4), cùng người nhận của form. */
export const TripInviteInput = z.object({
  userId: DirectUserId,
  tripId: z.string().uuid('Chọn một nhóm.'),
});
export type TripInviteInput = z.infer<typeof TripInviteInput>;

// ---------- Response của api (mục 3) ----------

/** Mục 3.1. */
export const DirectUser = z
  .object({
    userId: z.string(),
    displayName: z.string(),
    avatarPath: z.string().nullable(),
  })
  .passthrough();
export type DirectUser = z.infer<typeof DirectUser>;

/** Mục 3.2 `tripInvite`: tên và token lúc gửi; `tripId` `null` khi trip đã bị xoá. */
export const DirectTripInvite = z
  .object({
    tripId: z.string().nullable(),
    tripName: z.string(),
    token: z.string(),
  })
  .passthrough();
export type DirectTripInvite = z.infer<typeof DirectTripInvite>;

/**
 * Mục 3.2. `kind` là chuỗi mở (mục 6): bản sau có thể thêm loại tin, client bỏ qua loại lạ
 * (`isKnownMessage`).
 */
export const DirectMessage = z
  .object({
    id: MessageId,
    senderId: z.string(),
    isMine: z.boolean(),
    kind: z.string(),
    body: z.string().nullable(),
    tripInvite: DirectTripInvite.nullable(),
    createdAt: z.string(),
  })
  .passthrough();
export type DirectMessage = z.infer<typeof DirectMessage>;

/** Tin web hiện được: `text` có `body`, `trip_invite` có `tripInvite`. */
export function isKnownMessage(m: DirectMessage): boolean {
  return (
    (m.kind === 'text' && m.body !== null) || (m.kind === 'trip_invite' && m.tripInvite !== null)
  );
}

/** Mục 3.3. */
export const DirectConversation = z
  .object({ user: DirectUser, lastMessage: DirectMessage })
  .passthrough();
export type DirectConversation = z.infer<typeof DirectConversation>;

/** `GET /messages` (mục 4.1). */
export const DirectConversations = z
  .object({ conversations: z.array(DirectConversation).max(DIRECT_PAGE_SIZE) })
  .passthrough();
export type DirectConversations = z.infer<typeof DirectConversations>;

/** `GET /messages/{userId}` (mục 4.2): tin cũ → mới. */
export const DirectThread = z
  .object({
    user: DirectUser,
    messages: z.array(DirectMessage).max(DIRECT_PAGE_SIZE),
    hasMore: z.boolean(),
  })
  .passthrough();
export type DirectThread = z.infer<typeof DirectThread>;

// ---------- Realtime ----------

/** Một dòng `public.direct_messages` như Supabase Realtime gửi (tên cột snake_case). */
export const DirectMessageRow = z
  .object({
    id: MessageId,
    sender_id: z.string(),
    recipient_id: z.string(),
    kind: z.string(),
    body: z.string().nullable(),
    trip_id: z.string().nullable(),
    trip_name: z.string().nullable(),
    invite_token: z.string().nullable(),
    created_at: z.string().datetime({ offset: true }),
  })
  .passthrough();
export type DirectMessageRow = z.infer<typeof DirectMessageRow>;

/**
 * Một dòng Realtime thành Message của mục 3.2 khi đọc bởi `me`, hoặc `null` khi dòng sai hình
 * hay có loại web chưa biết: dòng hỏng bị bỏ, không ném lỗi.
 */
export function rowToDirectMessage(value: unknown, me: string): DirectMessage | null {
  const row = DirectMessageRow.safeParse(value);
  if (!row.success) return null;
  const r = row.data;
  const tripInvite =
    r.kind === 'trip_invite' && r.trip_name !== null && r.invite_token !== null
      ? { tripId: r.trip_id, tripName: r.trip_name, token: r.invite_token }
      : null;
  const message = DirectMessage.safeParse({
    id: r.id,
    senderId: r.sender_id,
    isMine: r.sender_id === me,
    kind: r.kind,
    body: r.kind === 'text' ? r.body : null,
    tripInvite,
    createdAt: new Date(r.created_at).toISOString(),
  });
  return message.success && isKnownMessage(message.data) ? message.data : null;
}

/** Mục 2: mọi `type` lỗi, status và title. */
export const MESSAGES_PROBLEMS = {
  'invalid-json': { status: 400, title: 'Malformed JSON' },
  validation: { status: 400, title: 'Invalid request', extra: 'errors' },
  unauthenticated: { status: 401, title: 'Authentication required' },
  'profile-not-found': { status: 404, title: 'Profile not found' },
  'recipient-not-found': { status: 404, title: 'Recipient not found' },
  'trip-not-found': { status: 404, title: 'Trip not found' },
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  'trip-full': { status: 409, title: 'Trip is full' },
  'invite-expired': { status: 410, title: 'Invite expired' },
  'body-too-large': { status: 413, title: 'Request body too large' },
  'unsupported-media-type': { status: 415, title: 'Unsupported media type' },
  internal: { status: 500, title: 'Internal error' },
  'database-unavailable': { status: 503, title: 'Database unavailable' },
} as const satisfies Record<string, { status: number; title: string; extra?: string }>;
export type MessagesProblemSlug = keyof typeof MESSAGES_PROBLEMS;
