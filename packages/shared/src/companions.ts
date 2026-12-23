import { z } from 'zod';

// Tìm bạn đồng hành: docs/contract/companions.md. Khớp tay với apps/api/src/companions/model.rs.

/** Ghi chú báo cáo tối đa (mục 4.5; cũng là check của `user_reports.detail` trong migration). */
export const REPORT_DETAIL_MAX = 500;

/** Độ dài `q` của ô tìm theo tên, tính theo code point (mục 4.6). */
export const COMPANION_SEARCH_MIN = 2;
export const COMPANION_SEARCH_MAX = 40;

/** Mục 3.5, theo thứ tự của contract. */
export const REPORT_REASONS = [
  'spam',
  'harassment',
  'fake_profile',
  'inappropriate',
  'other',
] as const;
export type ReportReason = (typeof REPORT_REASONS)[number];

/** Mục 3.2 `reasons`, theo thứ tự của contract. */
export const SUGGESTION_REASONS = ['interests', 'pace', 'budget', 'free_times'] as const;

/** Mục 4.5: ký tự điều khiển (Unicode Cc) ngoài xuống dòng và tab bị api từ chối. */
export function hasForbiddenControl(s: string): boolean {
  return [...s].some((ch) => {
    const c = ch.charCodeAt(0);
    return (c < 0x20 && ch !== '\n' && ch !== '\t') || (c >= 0x7f && c <= 0x9f);
  });
}

// ---------- Form web gửi ----------

/** Body của `PUT /me/companion` (mục 4.1). */
export const CompanionSettingsInput = z.object({ isPublic: z.boolean() });
export type CompanionSettingsInput = z.infer<typeof CompanionSettingsInput>;

/** `q` của `GET /companions/search` (mục 4.6), đã bỏ khoảng trắng hai đầu. */
export const CompanionSearchQuery = z
  .string()
  .trim()
  .refine((s) => !/\p{Cc}/u.test(s), 'Tên cần tìm có ký tự không hợp lệ.')
  .refine((s) => {
    const length = [...s].length;
    return length >= COMPANION_SEARCH_MIN && length <= COMPANION_SEARCH_MAX;
  }, `Gõ từ ${COMPANION_SEARCH_MIN} đến ${COMPANION_SEARCH_MAX} ký tự.`);

/** Người bị chặn hay báo cáo: UUID có gạch, như `{userId}` của mục 1. */
export const CompanionUserId = z.string().uuid('Người dùng không hợp lệ.');

/** Body của `PUT /me/reports/{userId}` (mục 4.5), cùng id người bị báo cáo của form. */
export const ReportInput = z.object({
  userId: CompanionUserId,
  reason: z.enum(REPORT_REASONS, { errorMap: () => ({ message: 'Chọn một lý do báo cáo.' }) }),
  // Textarea gửi xuống dòng dạng CRLF; api chỉ nhận `\n`.
  detail: z
    .string()
    .transform((s) => s.replace(/\r\n?/g, '\n'))
    .pipe(
      z
        .string()
        .trim()
        .max(REPORT_DETAIL_MAX, `Ghi chú tối đa ${REPORT_DETAIL_MAX} ký tự.`)
        .refine((s) => !hasForbiddenControl(s), 'Ghi chú có ký tự không hợp lệ.'),
    )
    .nullable()
    .transform((v) => (v ? v : null)),
});
export type ReportInput = z.infer<typeof ReportInput>;

// ---------- Response của api (mục 3) ----------

/** Mục 3.1. */
export const CompanionSettings = z.object({ isPublic: z.boolean() }).passthrough();
export type CompanionSettings = z.infer<typeof CompanionSettings>;

/**
 * Mục 3.6: một người tìm được, không có điểm. Mã nhịp đi, mức chi và lý do là chuỗi mở: bản sau có
 * thể thêm mã (mục 6), client phải hiện được mã lạ.
 */
export const CompanionMatch = z
  .object({
    userId: z.string(),
    displayName: z.string(),
    bio: z.string().nullable(),
    avatarPath: z.string().nullable(),
    sharedInterests: z.array(z.string()),
    pace: z.string().nullable(),
    dailyBudget: z.string().nullable(),
    reasons: z.array(z.string()),
  })
  .passthrough();
export type CompanionMatch = z.infer<typeof CompanionMatch>;

/** Mục 3.2. */
export const Suggestion = CompanionMatch.extend({ score: z.number().int().min(0).max(100) });
export type Suggestion = z.infer<typeof Suggestion>;

/** Mục 3.3 `state`. */
const CompanionState = z.enum(['needs-travel-profile', 'not-public', 'ok']);

/** `GET /companions/suggestions` (mục 3.3). */
export const Suggestions = z
  .object({
    state: CompanionState,
    isPublic: z.boolean(),
    items: z.array(Suggestion).max(20),
    scoredBy: z.enum(['model', 'rules']).nullable(),
  })
  .passthrough();
export type Suggestions = z.infer<typeof Suggestions>;

/** `GET /companions/search` (mục 3.7). */
export const SearchResult = z
  .object({
    state: CompanionState,
    isPublic: z.boolean(),
    items: z.array(CompanionMatch).max(20),
    hasMore: z.boolean(),
  })
  .passthrough();
export type SearchResult = z.infer<typeof SearchResult>;

/** Mục 3.4. */
export const Block = z
  .object({
    userId: z.string(),
    displayName: z.string(),
    blockedAt: z.string(),
  })
  .passthrough();
export type Block = z.infer<typeof Block>;

/** `GET /me/blocks` (mục 4.3). */
export const Blocks = z.object({ items: z.array(Block) }).passthrough();
export type Blocks = z.infer<typeof Blocks>;

/** Mục 3.5. `reason` là chuỗi mở (mục 6). */
export const Report = z
  .object({
    userId: z.string(),
    reason: z.string(),
    detail: z.string().nullable(),
    updatedAt: z.string(),
  })
  .passthrough();
export type Report = z.infer<typeof Report>;
