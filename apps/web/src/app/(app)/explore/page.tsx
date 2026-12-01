import type { Metadata } from 'next';
import Link from 'next/link';
import { filterPlaces, parseFilters, priceLabel } from '@/lib/places/filter';
import { openLabel, openStatus, saigonNow } from '@/lib/places/hours';
import { listPlaces } from '@/lib/places/queries';
import { CATEGORY_LABEL, PRICE_LEVEL_LABEL, type Category } from '@/lib/places/types';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import { ExploreResults, type ExploreRow } from './ExploreResults';

export const metadata: Metadata = { title: 'Khám phá · AI Travel Planner' };

type View = 'list' | 'map';
const VIEWS: [View, string][] = [
  ['list', 'Danh sách'],
  ['map', 'Bản đồ'],
];

type SearchParams = Promise<Record<string, string | string[] | undefined>>;

export default async function ExplorePage({ searchParams }: { searchParams: SearchParams }) {
  const params = await searchParams;

  if (!isSupabaseConfigured) {
    return (
      <main className={styles.main}>
        <h1 className={styles.title}>Khám phá Sài Gòn</h1>
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  const filters = parseFilters(params);
  const now = saigonNow();

  const all = await listPlaces();
  const results = filterPlaces(all, filters, now);
  const districts = districtOptions(all.map((p) => p.district));
  const hasFilters =
    filters.q || filters.category || filters.district || filters.priceLevel || filters.openNow;
  const view: View = params.view === 'map' ? 'map' : 'list';
  // Khung bản đồ chỉ khớp lại khi bộ lọc đổi.
  const fitKey = JSON.stringify(filters);
  const rows: ExploreRow[] = results.map((p) => {
    const status = openStatus(p.opening_hours, now);
    return {
      id: p.id,
      name: p.name,
      category: p.category,
      categoryLabel: CATEGORY_LABEL[p.category],
      district: p.district,
      setting: p.indoor_outdoor === 'indoor' ? 'trong nhà' : 'ngoài trời',
      lat: p.lat,
      lon: p.lon,
      open: status.open,
      openLabel: openLabel(status),
      priceLabel: priceLabel(p),
    };
  });

  const withParams = (changes: Record<string, string>) => {
    const qs = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) {
      if (typeof v === 'string') qs.set(k, v);
    }
    for (const [k, v] of Object.entries(changes)) qs.set(k, v);
    return `/explore?${qs.toString()}`;
  };

  return (
    <main className={styles.main}>
      <h1 className={styles.title}>Khám phá Sài Gòn</h1>

      <form method="get" action="/explore" className={styles.filters} role="search">
        <div className={styles.search}>
          <label htmlFor="explore-q" className={styles.sr}>
            Tìm địa điểm
          </label>
          <svg
            aria-hidden="true"
            width="20"
            height="20"
            viewBox="0 0 24 24"
            fill="none"
            stroke="#475467"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <circle cx="11" cy="11" r="7" />
            <path d="m20 20-3.5-3.5" />
          </svg>
          <input
            id="explore-q"
            name="q"
            type="search"
            defaultValue={filters.q}
            placeholder="Tìm quán ăn, bảo tàng, cà phê…"
            className={styles.searchInput}
          />
        </div>

        <label className={styles.toggle}>
          <input type="checkbox" name="open" value="1" defaultChecked={filters.openNow} />
          Đang mở
        </label>

        <label htmlFor="explore-category" className={styles.sr}>
          Loại
        </label>
        <select
          id="explore-category"
          name="category"
          defaultValue={filters.category}
          className={styles.select}
        >
          <option value="">Mọi loại</option>
          {(Object.keys(CATEGORY_LABEL) as Category[]).map((c) => (
            <option key={c} value={c}>
              {CATEGORY_LABEL[c]}
            </option>
          ))}
        </select>

        <label htmlFor="explore-district" className={styles.sr}>
          Quận
        </label>
        <select
          id="explore-district"
          name="district"
          defaultValue={filters.district}
          className={styles.select}
        >
          <option value="">Mọi quận</option>
          {districts.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
        </select>

        <label htmlFor="explore-price" className={styles.sr}>
          Mức giá
        </label>
        <select
          id="explore-price"
          name="price"
          defaultValue={filters.priceLevel ?? ''}
          className={styles.select}
        >
          <option value="">Mọi mức giá</option>
          {[1, 2, 3, 4].map((l) => (
            <option key={l} value={l}>
              {PRICE_LEVEL_LABEL[l]}
            </option>
          ))}
        </select>

        <button type="submit" className={styles.primaryButton}>
          Lọc
        </button>
        <input type="hidden" name="view" value={view} />
        {hasFilters && (
          <Link href={`/explore?view=${view}`} className={styles.ghostButton}>
            Xoá lọc
          </Link>
        )}
      </form>

      <nav aria-label="Chế độ xem" className={styles.viewToggle}>
        {VIEWS.map(([v, label]) => (
          <Link
            key={v}
            href={withParams({ view: v })}
            aria-current={view === v ? 'true' : undefined}
            className={styles.viewOption}
            scroll={false}
          >
            {label}
          </Link>
        ))}
      </nav>

      <div className={`${styles.split} ${view === 'map' ? styles.showMap : styles.showList}`}>
        <ExploreResults
          rows={rows}
          fitKey={fitKey}
          scopeNote={filters.openNow ? 'đang mở lúc này' : `trên tổng ${all.length}`}
        />
      </div>
    </main>
  );
}

/** Quận nhiều điểm lên trước. */
function districtOptions(districts: string[]): string[] {
  const count = new Map<string, number>();
  for (const d of districts) count.set(d, (count.get(d) ?? 0) + 1);
  return [...count.entries()]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], 'vi'))
    .map(([d]) => d);
}
