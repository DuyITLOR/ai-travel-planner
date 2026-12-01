'use client';

import Link from 'next/link';
import { useMemo, useState } from 'react';
import { PlacesMap, type MapPoint } from '@/components/PlacesMap';
import { inBounds } from '@/lib/places/area';
import type { Bounds } from '@/lib/places/map';
import type { Category } from '@/lib/places/types';
import styles from '../app.module.css';
import { CategoryIcon } from '../CategoryIcon';

const PAGE = 20;

/** Một dòng Khám phá đã định dạng trên server (giờ mở tính theo giờ Sài Gòn lúc tải trang). */
export type ExploreRow = {
  id: string;
  name: string;
  category: Category;
  categoryLabel: string;
  district: string;
  setting: string;
  lat: number;
  lon: number;
  open: boolean;
  openLabel: string;
  priceLabel: string;
};

/**
 * Danh sách và bản đồ của trang Khám phá. Bản đồ hiện mọi điểm khớp bộ lọc; danh sách chỉ hiện
 * các điểm trong khung bản đồ đang xem. Bản đồ chưa sẵn sàng hoặc đang ẩn thì danh sách hiện hết.
 * `scopeNote`: phần sau số điểm khi không theo khung ("đang mở lúc này", "trên tổng 150").
 */
export function ExploreResults({
  rows,
  fitKey,
  scopeNote,
}: {
  rows: ExploreRow[];
  fitKey: string;
  scopeNote: string;
}) {
  const [area, setArea] = useState<Bounds | null>(null);
  const [limit, setLimit] = useState(PAGE);
  const [highlightId, setHighlightId] = useState<string | null>(null);

  const points = useMemo<MapPoint[]>(
    () =>
      rows.map((r) => ({
        id: r.id,
        name: r.name,
        lat: r.lat,
        lon: r.lon,
        href: `/places/${r.id}`,
        details: [`${r.categoryLabel} · ${r.district}`, `${r.openLabel} · ${r.priceLabel}`],
      })),
    [rows],
  );

  const visible = area ? rows.filter((r) => inBounds(r, area)) : rows;
  const shown = visible.slice(0, limit);
  // Dòng đang rê có thể rời danh sách khi kéo bản đồ (không có mouseleave): bỏ tô sáng ghim.
  const activeHighlight = shown.some((r) => r.id === highlightId) ? highlightId : null;

  const changeArea = (next: Bounds | null) => {
    setArea(next);
    setLimit(PAGE);
  };

  const unhighlight = (id: string) =>
    setHighlightId((current) => (current === id ? null : current));

  return (
    <>
      <section aria-label="Kết quả" className={styles.list}>
        <span className={styles.count}>
          {area ? (
            <>
              <strong>{visible.length} điểm trong khu vực này</strong> · {rows.length} điểm khớp bộ
              lọc
            </>
          ) : (
            <>
              <strong>{rows.length} điểm</strong> {scopeNote}
            </>
          )}
        </span>

        {rows.length === 0 ? (
          <p className={styles.empty}>Không có điểm nào khớp bộ lọc. Thử bỏ bớt điều kiện.</p>
        ) : visible.length === 0 ? (
          <p className={styles.empty}>
            Không có điểm nào trong khu vực này. Kéo hoặc thu nhỏ bản đồ.
          </p>
        ) : (
          <ol className={styles.list}>
            {shown.map((r) => (
              <li key={r.id}>
                <Link
                  href={`/places/${r.id}`}
                  className={`${styles.card} ${highlightId === r.id ? styles.cardActive : ''}`}
                  onMouseEnter={() => setHighlightId(r.id)}
                  onMouseLeave={() => unhighlight(r.id)}
                  onFocus={() => setHighlightId(r.id)}
                  onBlur={() => unhighlight(r.id)}
                >
                  <span className={styles.thumb}>
                    <CategoryIcon category={r.category} size={28} />
                  </span>
                  <span className={styles.cardBody}>
                    <span className={styles.cardName}>{r.name}</span>
                    <span className={styles.cardMeta}>
                      {r.categoryLabel} · {r.district} · {r.setting}
                    </span>
                    <span className={styles.row}>
                      <span className={`${styles.badge} ${r.open ? '' : styles.badgeClosed}`}>
                        {r.openLabel}
                      </span>
                      <span className={styles.price}>{r.priceLabel}</span>
                    </span>
                  </span>
                </Link>
              </li>
            ))}
          </ol>
        )}

        {visible.length > shown.length && (
          <button
            type="button"
            className={styles.ghostButton}
            onClick={() => setLimit((l) => l + PAGE)}
          >
            Xem thêm {Math.min(PAGE, visible.length - shown.length)} điểm
          </button>
        )}
      </section>

      <PlacesMap
        points={points}
        fitKey={fitKey}
        ariaLabel="Bản đồ kết quả"
        className={styles.map}
        onAreaChange={changeArea}
        highlightId={activeHighlight}
      />
    </>
  );
}
