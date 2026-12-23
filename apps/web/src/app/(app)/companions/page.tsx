import { type CompanionMatch, CompanionSearchQuery } from '@atp/shared';
import type { Metadata } from 'next';
import { ApiProblem, fetchBlocks, fetchSuggestions, searchCompanions } from '@/lib/companions/api';
import { lora } from '@/lib/fonts';
import { avatarUrl } from '@/lib/posts/image';
import { DAILY_BUDGET_LABEL, PACE_LABEL, interestLabel } from '@/lib/profile/labels';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import companionStyles from './companions.module.css';
import {
  CompanionsView,
  type BlockedRow,
  type CompanionRow,
  type CompanionSearch,
} from './CompanionsView';

export const metadata: Metadata = { title: 'Bạn đồng hành · AI Travel Planner' };

/** Mục 3.2 `reasons`; mã web chưa biết (contract mục 6) thì không hiện. */
const REASON_LABEL: Record<string, string> = {
  interests: 'Sở thích chung',
  pace: 'Cùng nhịp đi',
  budget: 'Cùng mức chi',
  free_times: 'Trùng giờ rảnh',
};

const dateFormat = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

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
async function loadPeople(search: CompanionSearch) {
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

/** `?q=` của trang; lặp lại thì lấy giá trị cuối, như api (mục 4.6). Trống là không tìm. */
function readSearch(raw: string | string[] | undefined): CompanionSearch {
  const q = (Array.isArray(raw) ? raw.at(-1) : raw)?.trim() ?? '';
  if (!q) return { q, active: false, error: null };
  const parsed = CompanionSearchQuery.safeParse(q);
  return parsed.success
    ? { q: parsed.data, active: true, error: null }
    : { q, active: false, error: parsed.error.issues[0]?.message ?? 'Tên cần tìm không hợp lệ.' };
}

function Heading({ searching = false }: { searching?: boolean }) {
  return (
    <header className={companionStyles.head}>
      <h1 className={`${companionStyles.title} ${lora.className}`}>Bạn đồng hành</h1>
      <p className={companionStyles.lede}>
        {searching
          ? 'Tìm theo tên trong mọi người đang bật công khai.'
          : 'Tìm người hợp gu đi chơi cùng: AI chấm điểm theo sở thích, nhịp đi, mức chi và giờ rảnh.'}
      </p>
    </header>
  );
}

/** Câu báo khi không tải được trang, theo `type` của lỗi (docs/contract/companions.md mục 2). */
function loadError(e: unknown, searching: boolean): string {
  if (e instanceof ApiProblem && e.slug === 'unauthenticated') {
    return 'Phiên đăng nhập đã hết. Đăng nhập lại để tìm bạn đồng hành.';
  }
  return searching
    ? 'Chưa tìm được. Thử tải lại trang sau ít phút.'
    : 'Chưa tải được gợi ý. Thử tải lại trang sau ít phút.';
}

export default async function CompanionsPage({
  searchParams,
}: {
  searchParams: Promise<{ q?: string | string[] }>;
}) {
  if (!isSupabaseConfigured) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  const search = readSearch((await searchParams).q);
  let loaded;
  try {
    loaded = await Promise.all([loadPeople(search), fetchBlocks()]);
  } catch (e) {
    return (
      <main className={styles.main}>
        <Heading searching={search.active} />
        <p className={styles.empty} role="alert">
          {loadError(e, search.active)}
        </p>
      </main>
    );
  }
  const [people, blocks] = loaded;

  const blocked: BlockedRow[] = blocks.items.map((b) => ({
    userId: b.userId,
    name: b.displayName,
    blockedLabel: dateFormat.format(new Date(b.blockedAt)),
  }));

  return (
    <main className={styles.main}>
      <Heading searching={search.active} />
      <CompanionsView
        state={people.state}
        isPublic={people.isPublic}
        scoredBy={people.scoredBy}
        rows={people.rows}
        search={search}
        hasMore={people.hasMore}
        blocked={blocked}
      />
    </main>
  );
}
