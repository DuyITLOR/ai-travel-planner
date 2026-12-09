import type { Metadata } from 'next';
import { Suspense } from 'react';
import { WeatherStrip, WeatherStripFallback } from '@/components/WeatherStrip';
import { filterPlaces, parseFilters, priceLabel } from '@/lib/places/filter';
import { openLabel, openStatus, saigonNow } from '@/lib/places/hours';
import { placeImageUrl, publishableImages } from '@/lib/places/images';
import { listPlaces } from '@/lib/places/queries';
import { CATEGORY_LABEL, PRICE_LEVEL_LABEL, type Category } from '@/lib/places/types';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import { ExploreResults, type ExploreRow } from './ExploreResults';
import { SearchBox, type SearchPlace } from './SearchBox';
import { ViewToggle } from './ViewToggle';

export const metadata: Metadata = { title: 'Khám phá · AI Travel Planner' };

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
  // Từ khoá `q` được lọc ở client (ExploreResults) để gõ tới đâu lọc tới đó.
  const results = filterPlaces(all, { ...filters, q: '' }, now);
  const districts = districtOptions(all.map((p) => p.district));
  const hasFilters =
    filters.q || filters.category || filters.district || filters.priceLevel || filters.openNow;
  const view = params.view === 'map' ? 'map' : 'list';
  // Khung bản đồ chỉ khớp lại khi bộ lọc đổi; ExploreResults ghép thêm từ khoá.
  const fitKey = JSON.stringify({ ...filters, q: '' });
  const rows: ExploreRow[] = results.map((p) => {
    const status = openStatus(p.opening_hours, now);
    const cover = publishableImages(p.images)[0];
    return {
      id: p.id,
      name: p.name,
      nameEn: p.name_en,
      category: p.category,
      categoryLabel: CATEGORY_LABEL[p.category],
      district: p.district,
      setting: p.indoor_outdoor === 'indoor' ? 'trong nhà' : 'ngoài trời',
      lat: p.lat,
      lon: p.lon,
      open: status.open,
      openLabel: openLabel(status),
      priceLabel: priceLabel(p),
      photo: cover ? placeImageUrl(SUPABASE_URL, cover) : null,
    };
  });

  const searchPlaces: SearchPlace[] = rows.map((r) => ({
    id: r.id,
    name: r.name,
    nameEn: r.nameEn,
    category: r.category,
    categoryLabel: r.categoryLabel,
    district: r.district,
  }));

  return (
    <main className={styles.main}>
      <h1 className={styles.title}>Khám phá Sài Gòn</h1>
      <Suspense fallback={<WeatherStripFallback />}>
        <WeatherStrip />
      </Suspense>

      <form method="get" action="/explore" className={styles.filters} role="search">
        <SearchBox places={searchPlaces} />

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
          // `<a>` thay `<Link>`: tải lại trang để các ô của form (defaultValue) và ô tìm về trống;
          // điều hướng mềm giữ nguyên giá trị cũ trong ô.
          <a href={`/explore?view=${view}`} className={styles.ghostButton}>
            Xoá lọc
          </a>
        )}
      </form>

      <ViewToggle view={view} />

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
