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
  'too_far',
  'not_a_good_fit',
  'other',
] as const;
export type PlaceReportReason = (typeof PLACE_REPORT_REASONS)[number];

/** Báo sai thông tin địa điểm (mục 4.3): `other` bắt buộc có ghi chú. `itineraryId`: lịch đang
 * xem khi báo ("Báo từ một lịch"); rỗng, `null` hay thiếu là báo từ trang địa điểm (`undefined`). */
export const PlaceReportInput = z
  .object({
    placeId: z
      .string({ invalid_type_error: 'Địa điểm không hợp lệ.' })
      .regex(/^p\d{3}$/, 'Địa điểm không hợp lệ.'),
    itineraryId: z
      .union([z.literal(''), z.string().uuid('Lịch trình không hợp lệ.'), z.null()])
      .optional()
      .transform((v) => v || undefined),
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
    /** Mục 4.3 "Báo từ một lịch": lịch đã báo từ đó và cuộc chat Agent của nó (5.14). */
    itineraryId: z.string().uuid().nullable().optional(),
    conversationId: z.string().uuid().nullable().optional(),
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

// ---------- Nhật ký Agent (mục 5.13, 5.14; docs/contract/agent.md 4.10) ----------

/** Mục 5.13: `limit` 1–100, mặc định 50 (cũng là `LIST_MAX` của apps/api/src/agent/trace_store.rs). */
export const AGENT_CONVERSATIONS_LIMIT_MAX = 100;
export const AGENT_CONVERSATIONS_LIMIT_DEFAULT = 50;

const nonNegativeInt = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);

/** Mục 5.13 AgentConversationSummary. `lastOutcome` là chuỗi mở. */
export const AdminAgentConversation = z
  .object({
    id: z.string(),
    title: z.string(),
    userId: z.string(),
    ownerName: z.string().nullable(),
    createdAt: z.string(),
    updatedAt: z.string(),
    messageCount: nonNegativeInt,
    runCount: nonNegativeInt,
    lastOutcome: z.string().nullable(),
  })
  .passthrough();
export type AdminAgentConversation = z.infer<typeof AdminAgentConversation>;

/** `GET /admin/agent-conversations` (mục 5.13). */
export const AdminAgentConversations = z
  .object({ conversations: z.array(AdminAgentConversation) })
  .passthrough();
export type AdminAgentConversations = z.infer<typeof AdminAgentConversations>;

/**
 * Mục 5.14: một tin như agent.md 4.7. Admin chỉ xem, nên `role`, `kind` và `payload` được đọc lỏng: một
 * tin lạ không làm hỏng cả trang.
 */
export const AdminAgentMessage = z
  .object({
    id: z.number().int().positive().max(Number.MAX_SAFE_INTEGER),
    role: z.string(),
    kind: z.string(),
    text: z.string(),
    payload: z.unknown(),
    contextTokens: nonNegativeInt.nullable(),
    createdAt: z.string(),
  })
  .passthrough();
export type AdminAgentMessage = z.infer<typeof AdminAgentMessage>;

/** Một bước của trace (agent.md 4.10). `kind` là chuỗi mở: web bỏ qua `kind` lạ. */
export const AgentRunStep = z
  .object({
    seq: nonNegativeInt,
    kind: z.string(),
    name: z.string(),
    startMs: nonNegativeInt,
    durationMs: nonNegativeInt,
    ok: z.boolean(),
    detail: z.record(z.unknown()),
  })
  .passthrough();
export type AgentRunStep = z.infer<typeof AgentRunStep>;

/**
 * Một dòng log của lượt (agent.md 4.10 `logs`): `level` như `INFO`, `WARN`; `fields` là các trường
 * của dòng, đọc lỏng.
 */
export const AgentRunLogLine = z
  .object({
    time: z.string(),
    level: z.string(),
    target: z.string(),
    message: z.string(),
    fields: z.record(z.unknown()),
  })
  .passthrough();
export type AgentRunLogLine = z.infer<typeof AgentRunLogLine>;

/**
 * Mục 5.14 AgentRun. `outcome` và `limitHit` là chuỗi mở; `messageId` `null` khi tin không lưu được;
 * `planSeq` `null` với lượt ghi trước khi có kế hoạch. Ví dụ AgentRun của contract không có
 * `planSeq`, `limitHit`, `logs`, nên ba trường này thiếu thì đọc như lượt cũ.
 */
export const AgentRun = z
  .object({
    runId: z.string(),
    turn: z.enum(['suggest', 'schedule']),
    messageId: z.number().int().positive().max(Number.MAX_SAFE_INTEGER).nullable(),
    startedAt: z.string(),
    elapsedMs: nonNegativeInt,
    outcome: z.string(),
    model: z.string().nullable(),
    toolCalls: nonNegativeInt,
    modelCalls: nonNegativeInt,
    repairRounds: nonNegativeInt,
    promptTokens: nonNegativeInt,
    completionTokens: nonNegativeInt,
    steps: z.array(AgentRunStep),
    planSeq: nonNegativeInt.nullable().default(null),
    limitHit: z.string().nullable().default(null),
    logs: z.array(AgentRunLogLine).default([]),
  })
  .passthrough();
export type AgentRun = z.infer<typeof AgentRun>;

/** `GET /admin/agent-conversations/{conversationId}` (mục 5.14). */
export const AdminAgentConversationDetail = z
  .object({
    id: z.string(),
    title: z.string(),
    userId: z.string(),
    ownerName: z.string().nullable(),
    createdAt: z.string(),
    updatedAt: z.string(),
    messages: z.array(AdminAgentMessage),
    runs: z.array(AgentRun),
  })
  .passthrough();
export type AdminAgentConversationDetail = z.infer<typeof AdminAgentConversationDetail>;

// ---------- Chỉ số và alert của Agent (mục 5.15, 5.16; docs/contract/agent.md 4.11) ----------

/** Mục 5.15: cửa sổ `hours` 1–168, mặc định 24 (cũng là `HOURS_*` của apps/api/src/routes/admin.rs). */
export const AGENT_METRICS_HOURS_DEFAULT = 24;
export const AGENT_METRICS_HOURS_MAX = 168;

/** Micro-USD: số nguyên, không bao giờ số thực (agent.md 4.11). */
const microUsd = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);
/** Giây và phần trăm: số ≥ 0, có thể lẻ. */
const nonNegative = z.number().min(0);

const Percentiles = z
  .object({ p50: nonNegative.nullable(), p90: nonNegative.nullable() })
  .passthrough();

/** `GET /admin/agent-metrics` (mục 5.15). `outcome` và `rule` là chuỗi mở. */
export const AgentMetrics = z
  .object({
    from: z.string(),
    to: z.string(),
    hours: z.number().int().min(1).max(AGENT_METRICS_HOURS_MAX),
    turns: nonNegativeInt,
    plans: nonNegativeInt,
    plansPerHour: z.array(z.object({ hour: z.string(), plans: nonNegativeInt }).passthrough()),
    planSeconds: Percentiles,
    turnSeconds: Percentiles,
    toolCalls: z.object({ total: nonNegativeInt, wellFormed: nonNegativeInt }).passthrough(),
    repairRounds: z
      .object({ total: nonNegativeInt, runsWithRepairs: nonNegativeInt })
      .passthrough(),
    violationsBlocked: z
      .object({
        total: nonNegativeInt,
        byRule: z.array(z.object({ rule: z.string(), count: nonNegativeInt }).passthrough()),
      })
      .passthrough(),
    limitStops: z
      .object({
        toolCalls: nonNegativeInt,
        deadline: nonNegativeInt,
        repairs: nonNegativeInt,
        planSpent: nonNegativeInt,
        serverSchedule: nonNegativeInt,
      })
      .passthrough(),
    outcomes: z.array(z.object({ outcome: z.string(), count: nonNegativeInt }).passthrough()),
    tokens: z.object({ prompt: nonNegativeInt, completion: nonNegativeInt }).passthrough(),
    spend: z
      .object({ windowMicroUsd: microUsd, monthMicroUsd: microUsd, capMicroUsd: microUsd })
      .passthrough(),
    slo: z
      .object({
        turnSeconds: nonNegativeInt,
        targetPercent: nonNegativeInt,
        windowMinutes: nonNegativeInt,
        minTurns: nonNegativeInt,
        turnsInWindow: nonNegativeInt,
        withinPercent: nonNegative.max(100).nullable(),
        breached: z.boolean(),
      })
      .passthrough(),
  })
  .passthrough();
export type AgentMetrics = z.infer<typeof AgentMetrics>;

/** Mục 5.16 Alert. `rule` là chuỗi mở; `resolvedAt` `null` khi alert còn mở. */
export const AgentAlert = z
  .object({
    id: z.string(),
    rule: z.string(),
    firedAt: z.string(),
    resolvedAt: z.string().nullable(),
    valuePercent: nonNegative.max(100),
    targetPercent: nonNegativeInt,
    turnSeconds: nonNegativeInt,
    windowMinutes: nonNegativeInt,
    turnsInWindow: nonNegativeInt,
    runId: z.string(),
    notified: z.boolean(),
  })
  .passthrough();
export type AgentAlert = z.infer<typeof AgentAlert>;

/** `GET /admin/alerts` (mục 5.16). */
export const AgentAlerts = z.object({ alerts: z.array(AgentAlert) }).passthrough();
export type AgentAlerts = z.infer<typeof AgentAlerts>;

// ---------- Phiên lập lịch (mục 5.17; docs/contract/itineraries.md 4.8) ----------

/** Mục 5.17: tối đa bấy nhiêu phiên (cũng là `PLAN_SESSIONS_MAX` của apps/api/src/routes/admin.rs). */
export const PLAN_SESSIONS_MAX = 500;

/** Một phiên của mục 5.17. `mode` là chuỗi mở; `null` ở các trường của lúc lưu khi chưa lưu. */
export const PlanSession = z
  .object({
    id: z.string().uuid(),
    userId: z.string().uuid(),
    userName: z.string().nullable(),
    mode: z.string().nullable(),
    openedAt: z.string(),
    savedAt: z.string().nullable(),
    elapsedMs: nonNegativeInt.nullable(),
    edits: nonNegativeInt.nullable(),
    checksWithViolations: nonNegativeInt,
    violationsSeen: nonNegativeInt,
    rejectedSaves: nonNegativeInt,
    violationsBlocked: nonNegativeInt,
    agentViolationsBlocked: nonNegativeInt,
    itineraryId: z.string().uuid().nullable(),
    conversationId: z.string().uuid().nullable(),
  })
  .passthrough();
export type PlanSession = z.infer<typeof PlanSession>;

/** `GET /admin/plan-sessions` (mục 5.17). */
export const PlanSessions = z
  .object({
    from: z.string(),
    to: z.string(),
    hours: z.number().int().min(1).max(AGENT_METRICS_HOURS_MAX),
    sessions: z.array(PlanSession).max(PLAN_SESSIONS_MAX),
    medianSeconds: z
      .object({ agent: nonNegative.nullable(), manual: nonNegative.nullable() })
      .passthrough(),
    agentToManual: nonNegative.nullable(),
  })
  .passthrough();
export type PlanSessions = z.infer<typeof PlanSessions>;

// ---------- Dòng log của api (mục 5.18; docs/contract/agent.md 4.10 "Dòng log được lưu") ----------

/** Mục 5.18: cửa sổ mặc định (cũng là `LOGS_HOURS_DEFAULT` của apps/api/src/routes/admin.rs). */
export const ADMIN_LOGS_HOURS_DEFAULT = 168;
/** Mục 5.18: tối đa bấy nhiêu dòng khi có `id` và khi không (`BY_ID_MAX`, `LATEST_MAX` của apps/api/src/logs/model.rs). */
export const ADMIN_LOGS_BY_ID_MAX = 500;
export const ADMIN_LOGS_LATEST_MAX = 200;
/** Mục 5.18 `?level`. */
export const ADMIN_LOG_LEVELS = ['WARN', 'ERROR'] as const;
export type AdminLogLevel = (typeof ADMIN_LOG_LEVELS)[number];

/** Một dòng của mục 5.18. `level` là chuỗi mở; ba id của lượt `null` khi dòng nằm ngoài lượt. */
export const AdminLogLine = z
  .object({
    time: z.string(),
    level: z.string(),
    target: z.string(),
    message: z.string(),
    fields: z.record(z.unknown()),
    runId: z.string().nullable(),
    conversationId: z.string().nullable(),
    turn: z.string().nullable(),
    ids: z.array(z.string().uuid()),
  })
  .passthrough();
export type AdminLogLine = z.infer<typeof AdminLogLine>;

/** `GET /admin/logs` (mục 5.18), dòng mới trước. */
export const AdminLogs = z
  .object({
    from: z.string(),
    to: z.string(),
    hours: z.number().int().min(1).max(AGENT_METRICS_HOURS_MAX),
    id: z.string().uuid().nullable(),
    level: z.string().nullable(),
    lines: z.array(AdminLogLine).max(ADMIN_LOGS_BY_ID_MAX),
  })
  .passthrough();
export type AdminLogs = z.infer<typeof AdminLogs>;
