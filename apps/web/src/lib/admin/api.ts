import {
  AdminAgentConversationDetail,
  AdminAgentConversations,
  AdminApplication,
  AdminApplications,
  AdminLogs,
  AdminOverview,
  AdminPlaceReport,
  AdminPlaceReports,
  AdminPost,
  AdminPosts,
  AdminReport,
  AdminReports,
  type AdminReviewInput,
  AgentAlerts,
  AgentMetrics,
  type ApplicationStatus,
  BusinessFlag,
  Businesses,
  CompanionVisibility,
  type PlaceReportReviewInput,
  PlanSessions,
  type PostStatus,
  type ReportReviewInput,
  type ReportStatus,
} from '@atp/shared';
import { ApiProblem, apiCall as call } from '@/lib/api-server';
import { type LogSearch, adminLogsQuery } from './logs';

// Quản trị đi qua api Rust (docs/contract/admin.md mục 5). Chỉ chạy trên server: `apiCall` gửi kèm
// access token của phiên Supabase, api kiểm tra người gọi là admin.

export { ApiProblem };

const id = (value: string) => encodeURIComponent(value);

/** Mục 5.1. */
export function fetchAdminOverview() {
  return call('GET', '/admin/overview', AdminOverview);
}

/** Mục 5.2. */
export function fetchAdminPosts(status: PostStatus, before?: string) {
  const q = new URLSearchParams({ status });
  if (before) q.set('before', before);
  return call('GET', `/admin/posts?${q.toString()}`, AdminPosts);
}

/** Mục 5.3. */
export function reviewPostApi(postId: string, input: AdminReviewInput) {
  return call('POST', `/admin/posts/${id(postId)}/review`, AdminPost, input);
}

/** Mục 5.4. */
export function fetchAdminApplications(status: ApplicationStatus) {
  return call('GET', `/admin/business-applications?status=${status}`, AdminApplications);
}

/** Mục 5.5. */
export function reviewApplicationApi(applicationId: string, input: AdminReviewInput) {
  return call(
    'POST',
    `/admin/business-applications/${id(applicationId)}/review`,
    AdminApplication,
    input,
  );
}

/** Mục 5.6. */
export function fetchBusinesses() {
  return call('GET', '/admin/businesses', Businesses);
}

/** Mục 5.7. */
export function setBusinessApi(userId: string, isVerifiedBusiness: boolean) {
  return call('PUT', `/admin/users/${id(userId)}/business`, BusinessFlag, { isVerifiedBusiness });
}

/** Mục 5.10. */
export function setCompanionVisibilityApi(userId: string, hidden: boolean) {
  return call('PUT', `/admin/users/${id(userId)}/companion-visibility`, CompanionVisibility, {
    hidden,
  });
}

/** Mục 5.8. */
export function fetchAdminReports(status: ReportStatus) {
  return call('GET', `/admin/reports?status=${status}`, AdminReports);
}

/** Mục 5.9. */
export function reviewReportApi(reportId: string, input: ReportReviewInput) {
  return call('POST', `/admin/reports/${id(reportId)}/review`, AdminReport, input);
}

/** Mục 5.13: `agentId` là id một cuộc chat hoặc `runId` của một lượt; không có thì mọi cuộc. */
export function fetchAgentConversations(limit: number, agentId?: string) {
  const q = new URLSearchParams({ limit: String(limit) });
  if (agentId) q.set('id', agentId);
  return call('GET', `/admin/agent-conversations?${q.toString()}`, AdminAgentConversations);
}

/** Mục 5.14. */
export function fetchAgentConversation(conversationId: string) {
  return call(
    'GET',
    `/admin/agent-conversations/${id(conversationId)}`,
    AdminAgentConversationDetail,
  );
}

/** Mục 5.15: chỉ số của `hours` giờ gần nhất (1–168). */
export function fetchAgentMetrics(hours: number) {
  return call('GET', `/admin/agent-metrics?hours=${String(hours)}`, AgentMetrics);
}

/** Mục 5.16. */
export function fetchAgentAlerts() {
  return call('GET', '/admin/alerts', AgentAlerts);
}

/** Mục 5.11. */
export function fetchAdminPlaceReports(status: ReportStatus) {
  return call('GET', `/admin/place-reports?status=${status}`, AdminPlaceReports);
}

/** Mục 5.11 `?conversationId=`: báo cáo từ các lịch mà cuộc chat Agent này đã dựng, mọi trạng thái. */
export function fetchConversationPlaceReports(conversationId: string) {
  return call(
    'GET',
    `/admin/place-reports?conversationId=${id(conversationId)}`,
    AdminPlaceReports,
  );
}

/** Mục 5.17: phiên lập lịch mở trong `hours` giờ gần nhất (1–168). */
export function fetchPlanSessions(hours: number) {
  return call('GET', `/admin/plan-sessions?hours=${String(hours)}`, PlanSessions);
}

/** Mục 5.12. */
export function reviewPlaceReportApi(reportId: string, input: PlaceReportReviewInput) {
  return call('POST', `/admin/place-reports/${id(reportId)}/review`, AdminPlaceReport, input);
}

/** Mục 5.18: dòng log của api có `id`, hoặc dòng mới nhất khi không có. */
export function fetchAdminLogs(search: LogSearch) {
  return call('GET', `/admin/logs${adminLogsQuery(search)}`, AdminLogs);
}
