import type { Metadata } from 'next';
import { ApiProblem, fetchBlocks } from '@/lib/companions/api';
import { lora } from '@/lib/fonts';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import companionStyles from './companions.module.css';
import { CompanionsView, type BlockedRow } from './CompanionsView';
import { loadPeople } from './load-people';
import { readSearch } from './search';
import { SuggestionsLink } from './SuggestionsLink';

type SearchParams = Promise<{ q?: string | string[] }>;

export async function generateMetadata({
  searchParams,
}: {
  searchParams: SearchParams;
}): Promise<Metadata> {
  const search = readSearch((await searchParams).q);
  const page = 'Bạn đồng hành · AI Travel Planner';
  return { title: search.active ? `Tìm “${search.q}” · ${page}` : page };
}

const dateFormat = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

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

export default async function CompanionsPage({ searchParams }: { searchParams: SearchParams }) {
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
        <Heading />
        <p className={styles.empty} role="alert">
          {loadError(e, search.active)}
        </p>
        {search.active && (
          <SuggestionsLink
            text="Xem gợi ý"
            className={`${companionStyles.pillButton} ${companionStyles.wayOut}`}
          />
        )}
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
      <Heading searching={search.active && people.state === 'ok'} />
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
