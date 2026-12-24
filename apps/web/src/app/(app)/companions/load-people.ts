import type { CompanionMatch } from '@atp/shared';
import { fetchSuggestions, searchCompanions } from '@/lib/companions/api';
import { avatarUrl } from '@/lib/posts/image';
import { DAILY_BUDGET_LABEL, PACE_LABEL, interestLabel } from '@/lib/profile/labels';
import { SUPABASE_URL } from '@/lib/supabase/config';
import type { CompanionRow } from './CompanionsView';
import type { CompanionSearch } from './search';

/** Mục 3.2 `reasons`; mã web chưa biết (contract mục 6) thì không hiện. */
const REASON_LABEL: Record<string, string> = {
  interests: 'Sở thích chung',
  pace: 'Cùng nhịp đi',
  budget: 'Cùng mức chi',
  free_times: 'Trùng giờ rảnh',
};

const PACE_NAME: Record<string, string> = Object.fromEntries(
  Object.entries(PACE_LABEL).map(([code, { name }]) => [code, name]),
);

/** Nhãn tiếng Việt của một mã; mã web chưa biết (contract mục 6) thì hiện nguyên mã. */
function label<T extends string>(labels: Record<T, string>, code: string | null): string | null {
  if (code === null) return null;
  return (labels as Record<string, string | undefined>)[code] ?? code;
}

/** Một thẻ; `score` là `null` ở kết quả tìm (mục 3.6 không có điểm). */
function toRow(person: CompanionMatch, score: number | null): CompanionRow {
  return {
    userId: person.userId,
    name: person.displayName,
    initial: person.displayName.trim().charAt(0).toUpperCase() || '?',
    bio: person.bio,
    avatarSrc: avatarUrl(SUPABASE_URL, person.avatarPath),
    score,
    interests: person.sharedInterests.map(interestLabel),
    pace: label(PACE_NAME, person.pace),
    budget: label(DAILY_BUDGET_LABEL, person.dailyBudget),
    reasons: person.reasons.flatMap((r) => REASON_LABEL[r] ?? []),
  };
}

/** Phần trên trang theo `?q=`: đang tìm thì gọi search thay cho gợi ý, nên không gọi model. */
export async function loadPeople(search: CompanionSearch) {
  if (search.active) {
    const found = await searchCompanions(search.q);
    return {
      state: found.state,
      isPublic: found.isPublic,
      scoredBy: null,
      rows: found.items.map((m) => toRow(m, null)),
      hasMore: found.hasMore,
    };
  }
  const suggestions = await fetchSuggestions();
  return {
    state: suggestions.state,
    isPublic: suggestions.isPublic,
    scoredBy: suggestions.scoredBy,
    rows: suggestions.items.map((s) => toRow(s, s.score)),
    hasMore: false,
  };
}
