import {
  Block,
  Blocks,
  CompanionSettings,
  Report,
  type ReportReason,
  SearchResult,
  Suggestions,
} from '@atp/shared';
import { ApiProblem, apiCall as call } from '@/lib/api-server';

// Tìm bạn đồng hành đi qua api Rust (docs/contract/companions.md). Chỉ chạy trên server:
// `apiCall` gửi kèm access token của phiên Supabase, api tự kiểm tra token.

export { ApiProblem };

const userPath = (base: string, userId: string) => `${base}/${encodeURIComponent(userId)}`;

/** Mục 4.1. */
export function setPublicApi(isPublic: boolean) {
  return call('PUT', '/me/companion', CompanionSettings, { isPublic });
}

/** Mục 4.2. */
export function fetchSuggestions() {
  return call('GET', '/companions/suggestions', Suggestions);
}

/** Mục 4.6; `q` đã qua `CompanionSearchQuery`. */
export function searchCompanions(q: string) {
  return call('GET', `/companions/search?${new URLSearchParams({ q })}`, SearchResult);
}

/** Mục 4.3. */
export function fetchBlocks() {
  return call('GET', '/me/blocks', Blocks);
}

/** Mục 4.4: chặn (trả Block) hoặc bỏ chặn (204); cả hai chiều idempotent. */
export async function setBlockedApi(userId: string, blocked: boolean): Promise<void> {
  const path = userPath('/me/blocks', userId);
  if (blocked) await call('PUT', path, Block);
  else await call('DELETE', path, null);
}

/** Mục 4.5. */
export function reportApi(userId: string, reason: ReportReason, detail: string | null) {
  return call('PUT', userPath('/me/reports', userId), Report, { reason, detail });
}
