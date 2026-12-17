import type { Metadata } from 'next';
import { ApiProblem, fetchBlocks, fetchSuggestions } from '@/lib/companions/api';
import { lora } from '@/lib/fonts';
import { avatarUrl } from '@/lib/posts/image';
import { DAILY_BUDGET_LABEL, PACE_LABEL, interestLabel } from '@/lib/profile/labels';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import companionStyles from './companions.module.css';
import { CompanionsView, type BlockedRow, type CompanionRow } from './CompanionsView';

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

function Heading() {
  return (
    <header className={companionStyles.head}>
      <h1 className={`${companionStyles.title} ${lora.className}`}>Bạn đồng hành</h1>
      <p className={companionStyles.lede}>
        Tìm người hợp gu đi chơi cùng: AI chấm điểm theo sở thích, nhịp đi, mức chi và giờ rảnh.
      </p>
    </header>
  );
}

/** Câu báo khi không tải được trang, theo `type` của lỗi (docs/contract/companions.md mục 2). */
function loadError(e: unknown): string {
  if (e instanceof ApiProblem && e.slug === 'unauthenticated') {
    return 'Phiên đăng nhập đã hết. Đăng nhập lại để tìm bạn đồng hành.';
  }
  return 'Chưa tải được gợi ý. Thử tải lại trang sau ít phút.';
}

export default async function CompanionsPage() {
  if (!isSupabaseConfigured) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  let loaded;
  try {
    loaded = await Promise.all([fetchSuggestions(), fetchBlocks()]);
  } catch (e) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty} role="alert">
          {loadError(e)}
        </p>
      </main>
    );
  }
  const [suggestions, blocks] = loaded;

  const rows: CompanionRow[] = suggestions.items.map((s) => ({
    userId: s.userId,
    name: s.displayName,
    initial: s.displayName.trim().charAt(0).toUpperCase() || '?',
    bio: s.bio,
    avatarSrc: avatarUrl(SUPABASE_URL, s.avatarPath),
    score: s.score,
    interests: s.sharedInterests.map(interestLabel),
    pace: label(PACE_NAME, s.pace),
    budget: label(DAILY_BUDGET_LABEL, s.dailyBudget),
    reasons: s.reasons.flatMap((r) => REASON_LABEL[r] ?? []),
  }));
  const blocked: BlockedRow[] = blocks.items.map((b) => ({
    userId: b.userId,
    name: b.displayName,
    blockedLabel: dateFormat.format(new Date(b.blockedAt)),
  }));

  return (
    <main className={styles.main}>
      <Heading />
      <CompanionsView
        state={suggestions.state}
        isPublic={suggestions.isPublic}
        scoredBy={suggestions.scoredBy}
        rows={rows}
        blocked={blocked}
      />
    </main>
  );
}
