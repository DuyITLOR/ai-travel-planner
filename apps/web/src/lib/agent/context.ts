import type { AgentContext } from '@atp/shared';

const tokens = new Intl.NumberFormat('vi-VN');

/**
 * Phần trăm cửa sổ ngữ cảnh đã dùng, làm tròn, tối đa 100 (`tokens` có thể vượt `limit` khi api
 * cấu hình sai, docs/contract/agent.md mục 4.1). `null` khi api không báo `context`.
 */
export function contextPercent(ctx: AgentContext | null): number | null {
  if (!ctx) return null;
  return Math.min(100, Math.round((ctx.tokens / ctx.limit) * 100));
}

/** "9.840 / 65.536 token (15%)", hoặc `null` khi không có `context`. */
export function contextLabel(ctx: AgentContext | null): string | null {
  const percent = contextPercent(ctx);
  if (!ctx || percent === null) return null;
  return `${tokens.format(ctx.tokens)} / ${tokens.format(ctx.limit)} token (${percent}%)`;
}
