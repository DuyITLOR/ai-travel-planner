import type { Metadata } from 'next';
import { ApiProblem, fetchNotebook } from '@/lib/notebook/api';
import { dateLabel, notebookLists } from '@/lib/notebook/view';
import { priceLabel } from '@/lib/places/filter';
import { openLabel, openStatus, saigonNow } from '@/lib/places/hours';
import { placeImageUrl } from '@/lib/places/images';
import { listPlaces } from '@/lib/places/queries';
import { CATEGORY_LABEL, type PlaceSummary } from '@/lib/places/types';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import { lora } from '@/lib/fonts';
import styles from '../app.module.css';
import notebookStyles from './notebook.module.css';
import { NotebookView, type NotebookRow } from './NotebookView';

export const metadata: Metadata = { title: 'Sổ địa điểm · AI Travel Planner' };

function Heading() {
  return (
    <header className={notebookStyles.head}>
      <h1 className={`${notebookStyles.title} ${lora.className}`}>
        Sổ địa điểm
        <svg viewBox="0 0 96 24" className={notebookStyles.swoosh} aria-hidden="true">
          <path
            d="M4 16c22-8 52-12 88-10M18 21c20-5 42-7 66-6"
            fill="none"
            stroke="currentColor"
            strokeWidth="3"
            strokeLinecap="round"
          />
        </svg>
      </h1>
      <p className={notebookStyles.lede}>
        Lưu lại những địa điểm bạn muốn ghé thăm và đã khám phá.
      </p>
    </header>
  );
}

/** Câu báo khi không đọc được sổ, theo `type` của lỗi (docs/contract/notebook.md mục 2). */
function loadError(e: unknown): string {
  if (e instanceof ApiProblem && e.slug === 'unauthenticated') {
    return 'Phiên đăng nhập đã hết. Đăng nhập lại để xem sổ địa điểm.';
  }
  return 'Chưa tải được sổ địa điểm. Thử tải lại trang sau ít phút.';
}

export default async function NotebookPage() {
  if (!isSupabaseConfigured) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  const [loaded, places] = await Promise.all([
    fetchNotebook().then(
      (notebook) => ({ notebook, error: null }),
      (e: unknown) => ({ notebook: null, error: loadError(e) }),
    ),
    listPlaces(),
  ]);
  const { notebook } = loaded;
  if (notebook === null) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty} role="alert">
          {loaded.error}
        </p>
      </main>
    );
  }

  const now = saigonNow();
  const row = (p: PlaceSummary): NotebookRow => {
    const status = openStatus(p.opening_hours, now);
    return {
      id: p.id,
      name: p.name,
      category: p.category,
      categoryLabel: CATEGORY_LABEL[p.category],
      district: p.district,
      lat: p.lat,
      lon: p.lon,
      open: status.open,
      openLabel: openLabel(status),
      priceLabel: priceLabel(p),
      coverUrl: placeImageUrl(SUPABASE_URL, p.cover),
      visit: null,
    };
  };
  const lists = notebookLists(notebook, places);

  return (
    <main className={styles.main}>
      <Heading />
      <NotebookView
        wantToGo={lists.wantToGo.map((e) => row(e.place))}
        visited={lists.visited.map(({ place, visit }) => ({
          ...row(place),
          visit: {
            visitedLabel: dateLabel(visit.visitedAt),
            note: visit.note,
            review: visit.review ? { rating: visit.review.rating, body: visit.review.body } : null,
          },
        }))}
        stats={lists.stats}
      />
    </main>
  );
}
