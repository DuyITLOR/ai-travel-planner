'use client';

import Link from 'next/link';
import { useRouter, useSearchParams } from 'next/navigation';
import { useEffect, useMemo, useState } from 'react';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { CompassIcon } from '@/components/icons/CompassIcon';
import { PinIcon } from '@/components/icons/PinIcon';
import { TicketIcon } from '@/components/icons/TicketIcon';
import { PlacesMap, type MapPoint } from '@/components/PlacesMap';
import { SaveCardButton } from '@/components/SaveCardButton';
import { inBounds } from '@/lib/places/area';
import type { Bounds } from '@/lib/places/map';
import { PICK_PLACE_EVENT, matchesQuery, searchText } from '@/lib/places/search';
import type { Category } from '@/lib/places/types';
import styles from '../app.module.css';
import { CategoryIcon } from '../CategoryIcon';

const PAGE = 20;
/** Lọc theo từ khoá sau phím cuối bao lâu. */
const QUERY_DELAY_MS = 250;

/** Một dòng Khám phá đã định dạng trên server (giờ mở tính theo giờ Sài Gòn lúc tải trang). */
export type ExploreRow = {
  id: string;
  name: string;
  nameEn: string | null;
  category: Category;
  categoryLabel: string;
  district: string;
  setting: string;
  lat: number;
  lon: number;
  open: boolean;
  openLabel: string;
  priceLabel: string;
  /** URL ảnh bìa trong bucket place-images, null thì hiện icon category. */
  coverUrl: string | null;
};

/**
 * Danh sách và bản đồ của trang Khám phá. Bản đồ hiện mọi điểm khớp bộ lọc; danh sách chỉ hiện
 * các điểm trong khung bản đồ đang xem. Bản đồ chưa sẵn sàng hoặc đang ẩn thì danh sách hiện hết.
 * `rows` đã được server lọc theo mọi thứ trừ từ khoá: từ khoá `q` đọc từ URL, nơi `SearchBox` ghi nó
 * bằng `replaceState` mỗi lần gõ, và được áp dụng ở đây sau `QUERY_DELAY_MS`.
 * `scopeNote`: phần sau số điểm khi không theo khung ("đang mở lúc này", "trên tổng 150").
 * `savedIds`: nơi người đang xem đã lưu, để nút bookmark ở góc thẻ hiện đúng trạng thái.
 */
export function ExploreResults({
  rows,
  fitKey,
  scopeNote,
  signedIn,
  savedIds,
}: {
  rows: ExploreRow[];
  fitKey: string;
  scopeNote: string;
  signedIn: boolean;
  savedIds: string[];
}) {
  const router = useRouter();
  const q = useSearchParams().get('q') ?? '';
  const [dq, setDq] = useState(q);
  // `key` là tập điểm trên bản đồ lúc báo khung: tập đã đổi thì bản đồ chưa khớp lại xong.
  const [area, setArea] = useState<{ bounds: Bounds; key: string } | null>(null);
  const [page, setPage] = useState({ key: '', n: PAGE });
  const [highlightId, setHighlightId] = useState<string | null>(null);
  const [focus, setFocus] = useState<{ id: string; seq: number } | null>(null);

  useEffect(() => {
    const timer = setTimeout(() => setDq(q), QUERY_DELAY_MS);
    return () => clearTimeout(timer);
  }, [q]);

  // Danh sách, bản đồ và khung khớp đều theo `dq`, nên đổi cùng một lần render.
  const matched = useMemo(
    () => (dq.trim() ? rows.filter((r) => matchesQuery(searchText(r), dq)) : rows),
    [rows, dq],
  );

  const points = useMemo<MapPoint[]>(
    () =>
      matched.map((r) => ({
        id: r.id,
        name: r.name,
        lat: r.lat,
        lon: r.lon,
        href: `/places/${r.id}`,
        details: [`${r.categoryLabel} · ${r.district}`, `${r.openLabel} · ${r.priceLabel}`],
      })),
    [matched],
  );

  useEffect(() => {
    const onPick = (event: Event) => {
      if (!(event instanceof CustomEvent)) return;
      const detail: unknown = event.detail;
      if (
        typeof detail !== 'object' ||
        detail === null ||
        !('id' in detail) ||
        !('q' in detail) ||
        typeof detail.id !== 'string' ||
        typeof detail.q !== 'string'
      ) {
        return;
      }
      const { id, q: pickedQ } = detail;
      // Bản đồ đang ẩn, đang tải hoặc lỗi: sang trang chi tiết.
      if (area === null) {
        router.push(`/places/${id}`);
        return;
      }
      // Gợi ý tính theo chữ vừa gõ; áp từ khoá ngay để điểm được chọn có trên bản đồ.
      setDq(pickedQ);
      setFocus((current) => ({ id, seq: (current?.seq ?? 0) + 1 }));
    };
    window.addEventListener(PICK_PLACE_EVENT, onPick);
    return () => window.removeEventListener(PICK_PLACE_EVENT, onPick);
  }, [area, router]);

  const matchKey = useMemo(() => matched.map((r) => r.id).join('|'), [matched]);
  const bounds = area && area.key === matchKey ? area.bounds : null;
  const visible = bounds ? matched.filter((r) => inBounds(r, bounds)) : matched;
  const pageKey = `${matchKey}#${bounds ? bounds.flat().join(',') : ''}`;
  const limit = page.key === pageKey ? page.n : PAGE;
  const shown = visible.slice(0, limit);
  // Dòng đang rê có thể rời danh sách khi kéo bản đồ (không có mouseleave): bỏ tô sáng ghim.
  const activeHighlight = shown.some((r) => r.id === highlightId) ? highlightId : null;
  const query = dq.trim();
  const saved = useMemo(() => new Set(savedIds), [savedIds]);

  const changeArea = (next: Bounds | null) => setArea(next && { bounds: next, key: matchKey });

  const unhighlight = (id: string) =>
    setHighlightId((current) => (current === id ? null : current));

  return (
    <>
      <section aria-label="Kết quả" className={styles.list}>
        {/* Chỉ báo cho trình đọc màn hình khi từ khoá đổi, không phải mỗi lần kéo bản đồ. */}
        <span className={styles.sr} aria-live="polite">
          {query ? `${matched.length} điểm khớp “${query}”` : ''}
        </span>
        <span className={styles.count}>
          <CompassIcon size={22} className={styles.countIcon} />
          {bounds ? (
            <>
              <strong>{visible.length} điểm trong khu vực này</strong> ·{' '}
              {query
                ? `${matched.length} điểm khớp “${query}”`
                : `${matched.length} điểm khớp bộ lọc`}
            </>
          ) : query ? (
            <strong>
              {matched.length} điểm khớp “{query}”
            </strong>
          ) : (
            <>
              <strong>{matched.length} điểm</strong> {scopeNote}
            </>
          )}
        </span>

        {matched.length === 0 ? (
          <p className={styles.empty}>Không có điểm nào khớp bộ lọc. Thử bỏ bớt điều kiện.</p>
        ) : visible.length === 0 ? (
          <p className={styles.empty}>
            Không có điểm nào trong khu vực này. Kéo hoặc thu nhỏ bản đồ.
          </p>
        ) : (
          <ol className={styles.cardGrid}>
            {shown.map((r) => (
              <li key={r.id} className={styles.cardItem}>
                <Link
                  href={`/places/${r.id}`}
                  className={`${styles.card} ${highlightId === r.id ? styles.cardActive : ''}`}
                  onMouseEnter={() => setHighlightId(r.id)}
                  onMouseLeave={() => unhighlight(r.id)}
                  onFocus={() => setHighlightId(r.id)}
                  onBlur={() => unhighlight(r.id)}
                >
                  <span className={styles.thumb}>
                    {r.coverUrl ? (
                      // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
                      <img
                        src={r.coverUrl}
                        alt=""
                        loading="lazy"
                        decoding="async"
                        className={styles.thumbPhoto}
                      />
                    ) : (
                      <CategoryIcon category={r.category} size={44} />
                    )}
                    {/* Nhãn mở/đóng nổi trên góc ảnh; góc bên kia là nút lưu (SaveCardButton). */}
                    <span className={`${styles.badge} ${r.open ? '' : styles.badgeClosed}`}>
                      <ClockIcon size={16} />
                      {r.openLabel}
                    </span>
                  </span>
                  <span className={styles.cardBody}>
                    <span className={styles.cardName}>{r.name}</span>
                    <span className={styles.cardMeta}>
                      <PinIcon size={16} className={styles.cardMetaIcon} />
                      {r.categoryLabel} · {r.district} · {r.setting}
                    </span>
                    <span className={styles.price}>
                      <TicketIcon size={16} />
                      {r.priceLabel}
                    </span>
                  </span>
                </Link>
                <SaveCardButton
                  placeId={r.id}
                  placeName={r.name}
                  signedIn={signedIn}
                  saved={saved.has(r.id)}
                />
              </li>
            ))}
          </ol>
        )}

        {visible.length > shown.length && (
          <button
            type="button"
            className={styles.ghostButton}
            onClick={() => setPage({ key: pageKey, n: limit + PAGE })}
          >
            Xem thêm {Math.min(PAGE, visible.length - shown.length)} điểm
          </button>
        )}
      </section>

      <PlacesMap
        points={points}
        fitKey={`${fitKey}|${query}`}
        ariaLabel="Bản đồ kết quả"
        className={styles.map}
        onAreaChange={changeArea}
        highlightId={activeHighlight}
        focus={focus}
      />
    </>
  );
}
