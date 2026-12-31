import type { Metadata } from 'next';
import Image from 'next/image';
import { Suspense } from 'react';
import { BuildingIcon } from '@/components/icons/BuildingIcon';
import { ChevronDownIcon } from '@/components/icons/ChevronDownIcon';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { FilterIcon } from '@/components/icons/FilterIcon';
import { GridIcon } from '@/components/icons/GridIcon';
import { TagIcon } from '@/components/icons/TagIcon';
import { WeatherStrip, WeatherStripFallback } from '@/components/WeatherStrip';
import { fetchNotebook } from '@/lib/notebook/api';
import { PRICE_FILTER_LABEL, filterPlaces, parseFilters, priceLabel } from '@/lib/places/filter';
import { dayLabel, formatClock, openLabel, openStatus, saigonNow } from '@/lib/places/hours';
import { placeImageUrl } from '@/lib/places/images';
import { listPlaces } from '@/lib/places/queries';
import { CATEGORY_LABEL, DAYS, type Category } from '@/lib/places/types';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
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

  const [all, user] = await Promise.all([listPlaces(), currentUser()]);
  // Nơi đã lưu của người đang xem, cho nút bookmark trên thẻ; api lỗi thì coi như chưa lưu gì.
  const notebook = user ? await fetchNotebook().catch(() => null) : null;
  const savedIds = notebook?.saved.map((s) => s.placeId) ?? [];
  // Từ khoá `q` được lọc ở client (ExploreResults) để gõ tới đâu lọc tới đó.
  const results = filterPlaces(all, { ...filters, q: '' }, now);
  const districts = districtOptions(all.map((p) => p.district));
  const hasFilters =
    filters.q ||
    filters.category ||
    filters.district ||
    filters.priceLevel ||
    filters.openNow ||
    filters.openAt;
  // Nhãn mở/đóng của mỗi điểm tính tại giờ đã chọn ("Mở lúc"), không thì lúc này.
  const at = filters.openAt ?? now;
  const atValue = filters.openAt ? formatClock(filters.openAt.minutes) : '';
  const view = params.view === 'map' ? 'map' : 'list';
  // Khung bản đồ chỉ khớp lại khi bộ lọc đổi; ExploreResults ghép thêm từ khoá.
  const fitKey = JSON.stringify({ ...filters, q: '' });
  const rows: ExploreRow[] = results.map((p) => {
    const status = openStatus(p.opening_hours, at);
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
      coverUrl: placeImageUrl(SUPABASE_URL, p.cover),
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
    <main className={`${styles.main} ${styles.exploreMain}`}>
      {/* Một form GET gồm ô tìm và hàng bộ lọc; tấm của form nổi đè lên mép dưới banner. */}
      <form method="get" action="/explore" className={styles.exploreForm} role="search">
        <header className={styles.exploreHero}>
          <div className={styles.exploreHeroArt} aria-hidden="true">
            <Image
              src="/images/explore-hero.webp"
              alt=""
              fill
              priority
              sizes="(max-width: 900px) 100vw, calc(100vw - 240px)"
              className={styles.exploreHeroImage}
            />
          </div>
          <div className={styles.exploreHeroText}>
            <p className={styles.exploreKicker}>
              {all.length} địa điểm đã kiểm tra giờ mở cửa và giá
            </p>
            <h1 className={styles.exploreTitle}>
              Khám phá <span className={styles.exploreTitleCity}>Sài Gòn</span>
            </h1>
          </div>
        </header>

        <div className={styles.searchPanel}>
          <div className={styles.searchRow}>
            <SearchBox places={searchPlaces} />
            <button type="submit" className={`${styles.primaryButton} ${styles.searchSubmit}`}>
              <FilterIcon size={18} />
              Lọc
            </button>
            {hasFilters && (
              // `<a>` thay `<Link>`: tải lại trang để các ô của form (defaultValue) và ô tìm về trống;
              // điều hướng mềm giữ nguyên giá trị cũ trong ô.
              <a
                href={`/explore?view=${view}`}
                className={`${styles.ghostButton} ${styles.searchClearAll}`}
              >
                Xoá lọc
              </a>
            )}
          </div>

          <div className={styles.filters}>
            <label className={styles.toggle}>
              <input type="checkbox" name="open" value="1" defaultChecked={filters.openNow} />
              Đang mở
            </label>

            <fieldset className={styles.openAt}>
              <legend className={styles.sr}>Mở cửa lúc</legend>
              <label htmlFor="explore-day" className={styles.openAtLabel}>
                Mở lúc
              </label>
              <span className={styles.selectWrap}>
                <select
                  id="explore-day"
                  name="day"
                  defaultValue={filters.openAt?.day ?? ''}
                  className={`${styles.select} ${styles.selectPlain}`}
                >
                  <option value="">Thứ…</option>
                  {DAYS.map((d) => (
                    <option key={d} value={d}>
                      {dayLabel(d)}
                    </option>
                  ))}
                </select>
                <ChevronDownIcon size={18} className={styles.selectChevron} />
              </span>
              <label htmlFor="explore-at" className={styles.sr}>
                Giờ
              </label>
              <span className={styles.selectWrap}>
                <ClockIcon size={18} className={styles.selectIcon} />
                <select
                  id="explore-at"
                  name="at"
                  defaultValue={atValue}
                  className={`${styles.select} ${styles.selectTime}`}
                >
                  <option value="">Giờ…</option>
                  {timeOptions(atValue).map((t) => (
                    <option key={t} value={t}>
                      {t}
                    </option>
                  ))}
                </select>
                <ChevronDownIcon size={18} className={styles.selectChevron} />
              </span>
            </fieldset>

            <label htmlFor="explore-category" className={styles.sr}>
              Loại
            </label>
            <span className={styles.selectWrap}>
              <GridIcon size={18} className={styles.selectIcon} />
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
              <ChevronDownIcon size={18} className={styles.selectChevron} />
            </span>

            <label htmlFor="explore-district" className={styles.sr}>
              Quận
            </label>
            <span className={styles.selectWrap}>
              <BuildingIcon size={18} className={styles.selectIcon} />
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
              <ChevronDownIcon size={18} className={styles.selectChevron} />
            </span>

            <label htmlFor="explore-price" className={styles.sr}>
              Mức giá
            </label>
            <span className={styles.selectWrap}>
              <TagIcon size={18} className={styles.selectIcon} />
              <select
                id="explore-price"
                name="price"
                defaultValue={filters.priceLevel ?? ''}
                className={styles.select}
              >
                <option value="">Mọi mức giá</option>
                {/* Mức chi tối đa mỗi người: điểm rẻ hơn cũng hợp (PlaceFilters.priceLevel). */}
                {Object.entries(PRICE_FILTER_LABEL).map(([l, label]) => (
                  <option key={l} value={l}>
                    {label}
                  </option>
                ))}
              </select>
              <ChevronDownIcon size={18} className={styles.selectChevron} />
            </span>

            <input type="hidden" name="view" value={view} />
          </div>
        </div>
      </form>

      <Suspense fallback={<WeatherStripFallback />}>
        <WeatherStrip />
      </Suspense>

      <ViewToggle view={view} />

      <div className={`${styles.split} ${view === 'map' ? styles.showMap : styles.showList}`}>
        <ExploreResults
          rows={rows}
          fitKey={fitKey}
          scopeNote={
            filters.openAt
              ? `mở lúc ${formatClock(filters.openAt.minutes)} ${dayLabel(filters.openAt.day)}`
              : filters.openNow
                ? 'đang mở lúc này'
                : `trên tổng ${all.length}`
          }
          signedIn={user !== null}
          savedIds={savedIds}
        />
      </div>
    </main>
  );
}

/**
 * Giờ cho ô "Mở lúc": mỗi 30 phút trong ngày. Giờ lẻ đang có trong URL (vd. 17:45 từ một link cũ)
 * được chèn vào đúng chỗ để ô vẫn hiện nó.
 */
function timeOptions(current: string): string[] {
  const times = Array.from({ length: 48 }, (_, i) => formatClock(i * 30));
  if (current && !times.includes(current)) times.push(current);
  return times.sort();
}

/** Quận nhiều điểm lên trước. */
function districtOptions(districts: string[]): string[] {
  const count = new Map<string, number>();
  for (const d of districts) count.set(d, (count.get(d) ?? 0) + 1);
  return [...count.entries()]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], 'vi'))
    .map(([d]) => d);
}
