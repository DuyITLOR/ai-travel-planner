import { z } from 'zod';
import { hasForbiddenControl } from './companions';
import { PostAuthor, PostObject, withImagePaths } from './posts';

// Quản trị và đơn doanh nghiệp: docs/contract/admin.md. Khớp tay với apps/api/src/admin/model.rs.

/** Ghi chú (`note`, `detail`) tối đa (mục 1; cũng là check của migration admin). */
export const ADMIN_NOTE_MAX = 500;
/** Mục 4.2 (cũng là check của `business_applications` trong migration). */
export const BUSINESS_NAME_MAX = 80;
export const BUSINESS_CONTACT_MAX = 120;

/**
 * Trạng thái của đơn (mục 4.0) và báo cáo (mục 5.0). Response đọc chúng bằng `z.string()` vì bản sau
 * có thể thêm giá trị (mục 6); các hằng này là giá trị web biết hiện và gửi trong query.
 */
export const APPLICATION_STATUSES = ['pending', 'approved', 'rejected'] as const;
export type ApplicationStatus = (typeof APPLICATION_STATUSES)[number];
export const REPORT_STATUSES = ['open', 'resolved', 'dismissed'] as const;
export type ReportStatus = (typeof REPORT_STATUSES)[number];

// ---------- Form web gửi ----------

/** Ghi chú của mục 1: CRLF của textarea thành `\n`, bỏ khoảng trắng, rỗng là `null`. */
const note = z
  .string()
  .transform((s) => s.replace(/\r\n?/g, '\n'))
  .pipe(
    z
      .string()
      .trim()
      .max(ADMIN_NOTE_MAX, `Ghi chú tối đa ${ADMIN_NOTE_MAX} ký tự.`)
      .refine((s) => !hasForbiddenControl(s), 'Ghi chú có ký tự không hợp lệ.'),
  )
  .nullable()
  .transform((v) => (v ? v : null));

/** Body của 5.3 và 5.5: `reject` bắt buộc có lý do. */
export const AdminReviewInput = z
  .object({
    decision: z.enum(['approve', 'reject'], {
      errorMap: () => ({ message: 'Chọn duyệt hoặc từ chối.' }),
    }),
    note,
  })
  .superRefine((v, ctx) => {
    if (v.decision === 'reject' && v.note === null) {
      ctx.addIssue({ code: 'custom', path: ['note'], message: 'Nhập lý do từ chối.' });
    }
  });
export type AdminReviewInput = z.infer<typeof AdminReviewInput>;

/** Body của 5.9: chỉ ẩn khỏi gợi ý khi đánh dấu đã xử lý. */
export const ReportReviewInput = z
  .object({
    decision: z.enum(['resolve', 'dismiss'], {
      errorMap: () => ({ message: 'Chọn đã xử lý hoặc bỏ qua.' }),
    }),
    hideProfile: z.boolean().default(false),
    note,
  })
  .superRefine((v, ctx) => {
    if (v.hideProfile && v.decision !== 'resolve') {
      ctx.addIssue({
        code: 'custom',
        path: ['hideProfile'],
        message: 'Chỉ ẩn khỏi gợi ý khi đánh dấu đã xử lý.',
      });
    }
  });
export type ReportReviewInput = z.infer<typeof ReportReviewInput>;

/** Lỗi của một địa điểm (mục 4.3; cũng là check của `place_reports` trong migration). */
export const PLACE_REPORT_REASONS = [
  'closed',
  'wrong_address',
  'wrong_description',
  'wrong_price',
  'wrong_hours',
  'wrong_route',
  'other',
] as const;
export type PlaceReportReason = (typeof PLACE_REPORT_REASONS)[number];

/** Báo sai thông tin địa điểm (mục 4.3): `other` bắt buộc có ghi chú. */
export const PlaceReportInput = z
  .object({
    placeId: z
      .string({ invalid_type_error: 'Địa điểm không hợp lệ.' })
      .regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.'),
    reason: z.enum(PLACE_REPORT_REASONS, {
      errorMap: () => ({ message: 'Chọn thông tin bị sai.' }),
    }),
    detail: note,
  })
  .superRefine((v, ctx) => {
    if (v.reason === 'other' && v.detail === null) {
      ctx.addIssue({
        code: 'custom',
        path: ['detail'],
        message: 'Nhập ghi chú để quản trị viên biết sai ở đâu.',
      });
    }
  });
export type PlaceReportInput = z.infer<typeof PlaceReportInput>;

/** Body của 5.12. */
export const PlaceReportReviewInput = z.object({
  decision: z.enum(['resolve', 'dismiss'], {
    errorMap: () => ({ message: 'Chọn đã xử lý hoặc bỏ qua.' }),
  }),
  note,
});
export type PlaceReportReviewInput = z.infer<typeof PlaceReportReviewInput>;

/** Body của 4.2. */
export const BusinessApplicationInput = z.object({
  businessName: z
    .string()
    .trim()
    .min(1, 'Nhập tên doanh nghiệp.')
    .max(BUSINESS_NAME_MAX, `Tên doanh nghiệp tối đa ${BUSINESS_NAME_MAX} ký tự.`),
  contact: z
    .string()
    .trim()
    .min(1, 'Nhập cách liên hệ (số điện thoại, email hay trang web).')
    .max(BUSINESS_CONTACT_MAX, `Liên hệ tối đa ${BUSINESS_CONTACT_MAX} ký tự.`),
  detail: note,
  placeId: z
    .string()
    .regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.')
    .nullable()
    .default(null),
});
export type BusinessApplicationInput = z.infer<typeof BusinessApplicationInput>;

// ---------- Response của api ----------

/** Mục 4.0. */
export const Application = z
  .object({
    id: z.string(),
    status: z.string(),
    businessName: z.string(),
    contact: z.string(),
    detail: z.string().nullable(),
    placeId: z.string().nullable(),
    reviewNote: z.string().nullable(),
    reviewedAt: z.string().nullable(),
    createdAt: z.string(),
  })
  .passthrough();
export type Application = z.infer<typeof Application>;

/** `GET /me/business-application` (mục 4.1): đơn mới nhất, `null` khi chưa nộp. */
export const MyBusinessApplication = z
  .object({ application: Application.nullable() })
  .passthrough();
export type MyBusinessApplication = z.infer<typeof MyBusinessApplication>;

/**
 * Mục 5.0: Post cộng thời điểm và người duyệt. `status` là chuỗi: mục 6 cho thêm giá trị sau này, và một
 * giá trị lạ không được làm hỏng cả danh sách.
 */
export const AdminPost = PostObject.extend({
  status: z.string(),
  reviewedAt: z.string().nullable(),
  reviewedBy: z.string().nullable(),
}).transform(withImagePaths);
export type AdminPost = z.infer<typeof AdminPost>;

/** `GET /admin/posts` (mục 5.2). */
export const AdminPosts = z
  .object({ posts: z.array(AdminPost), nextBefore: z.string().nullable() })
  .passthrough();
export type AdminPosts = z.infer<typeof AdminPosts>;

/** Mục 5.0: đơn cộng hồ sơ hiện tại của người nộp. */
export const AdminApplication = Application.extend({ applicant: PostAuthor });
export type AdminApplication = z.infer<typeof AdminApplication>;

/** `GET /admin/business-applications` (mục 5.4). */
export const AdminApplications = z
  .object({ applications: z.array(AdminApplication) })
  .passthrough();
export type AdminApplications = z.infer<typeof AdminApplications>;

/** Mục 5.0. */
export const Business = z
  .object({
    id: z.string(),
    displayName: z.string(),
    avatarPath: z.string().nullable(),
    approvedAt: z.string().nullable(),
  })
  .passthrough();
export type Business = z.infer<typeof Business>;

/** `GET /admin/businesses` (mục 5.6). */
export const Businesses = z.object({ businesses: z.array(Business) }).passthrough();
export type Businesses = z.infer<typeof Businesses>;

/** `PUT /admin/users/{userId}/business` (mục 5.7). */
export const BusinessFlag = z
  .object({ userId: z.string(), isVerifiedBusiness: z.boolean() })
  .passthrough();
export type BusinessFlag = z.infer<typeof BusinessFlag>;

/** `PUT /admin/users/{userId}/companion-visibility` (mục 5.10). */
export const CompanionVisibility = z
  .object({ userId: z.string(), hidden: z.boolean() })
  .passthrough();
export type CompanionVisibility = z.infer<typeof CompanionVisibility>;

/** Mục 5.0. `reason` là chuỗi mở như Report của companions.md. */
export const AdminReport = z
  .object({
    id: z.string(),
    status: z.string(),
    reason: z.string(),
    detail: z.string().nullable(),
    reporter: PostAuthor,
    reported: PostAuthor,
    reportedHidden: z.boolean(),
    otherReportCount: z.number().int().nonnegative(),
    createdAt: z.string(),
    updatedAt: z.string(),
    resolutionNote: z.string().nullable(),
    resolvedAt: z.string().nullable(),
  })
  .passthrough();
export type AdminReport = z.infer<typeof AdminReport>;

/** `GET /admin/reports` (mục 5.8). */
export const AdminReports = z.object({ reports: z.array(AdminReport) }).passthrough();
export type AdminReports = z.infer<typeof AdminReports>;

/** Mục 4.3: báo cáo trả về cho người báo. `reason`, `status` là chuỗi mở (mục 6). */
export const PlaceReport = z
  .object({
    id: z.string(),
    placeId: z.string(),
    reason: z.string(),
    detail: z.string().nullable(),
    status: z.string(),
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .passthrough();
export type PlaceReport = z.infer<typeof PlaceReport>;

/** Mục 5.0. */
export const AdminPlaceReport = z
  .object({
    id: z.string(),
    status: z.string(),
    reason: z.string(),
    detail: z.string().nullable(),
    place: z.object({ id: z.string(), name: z.string() }).passthrough(),
    reporter: PostAuthor,
    createdAt: z.string(),
    updatedAt: z.string(),
    resolutionNote: z.string().nullable(),
    resolvedAt: z.string().nullable(),
  })
  .passthrough();
export type AdminPlaceReport = z.infer<typeof AdminPlaceReport>;

/** `GET /admin/place-reports` (mục 5.11). */
export const AdminPlaceReports = z.object({ reports: z.array(AdminPlaceReport) }).passthrough();
export type AdminPlaceReports = z.infer<typeof AdminPlaceReports>;

const count = z.number().int().nonnegative();

/** `GET /admin/overview` (mục 5.1). */
export const AdminOverview = z
  .object({
    pendingPosts: count,
    pendingApplications: count,
    openReports: count,
    // Api bản trước chưa có trường này.
    openPlaceReports: count.default(0),
  })
  .passthrough();
export type AdminOverview = z.infer<typeof AdminOverview>;
