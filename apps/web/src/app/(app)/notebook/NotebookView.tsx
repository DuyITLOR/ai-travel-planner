'use client';

import Link from 'next/link';
import { useMemo, useState } from 'react';
import { CalendarIcon } from '@/components/icons/CalendarIcon';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { CompassIcon } from '@/components/icons/CompassIcon';
import { PinIcon } from '@/components/icons/PinIcon';
import { TicketIcon } from '@/components/icons/TicketIcon';
import { PlaceNotebookActions } from '@/components/PlaceNotebookActions';
import { PlacesMap, type MapPoint } from '@/components/PlacesMap';
import { ReviewDialog } from '@/components/ReviewDialog';
import { EXPLORE_PATH } from '@/lib/auth/routes';
import { lora } from '@/lib/fonts';
import type { NotebookStats } from '@/lib/notebook/view';
import { starText } from '@/lib/notebook/view';
import type { Category } from '@/lib/places/types';
import appStyles from '../app.module.css';
import { CategoryIcon } from '../CategoryIcon';
import styles from './notebook.module.css';

/** Một địa điểm trong sổ, đã định dạng trên server (giờ mở tính theo giờ Sài Gòn lúc tải trang). */
export type NotebookRow = {
  id: string;
  name: string;
  category: Category;
  categoryLabel: string;
  district: string;
  lat: number;
  lon: number;
  open: boolean;
  openLabel: string;
  priceLabel: string;
  coverUrl: string | null;
  /** Lần check-in của người dùng; `null` ở tab Muốn đi. */
  visit: {
    visitedLabel: string;
    note: string | null;
    review: { rating: number; body: string | null } | null;
  } | null;
};

type Tab = 'want' | 'visited';
type Mode = 'list' | 'map';

/**
 * Hai tab Muốn đi / Đã đi, danh sách bên trái và bản đồ bên phải (artboard so-dia-diem-1, -2);
 * màn hẹp có nút chuyển Danh sách / Bản đồ (so-dia-diem-4).
 */
export function NotebookView({
  wantToGo,
  visited,
  stats,
}: {
  wantToGo: NotebookRow[];
  visited: NotebookRow[];
  stats: NotebookStats;
}) {
  const [tab, setTab] = useState<Tab>(
    wantToGo.length === 0 && visited.length > 0 ? 'visited' : 'want',
  );
  const [mode, setMode] = useState<Mode>('list');
  const rows = tab === 'want' ? wantToGo : visited;

  const points = useMemo<MapPoint[]>(
    () =>
      rows.map((r) => ({
        id: r.id,
        name: r.name,
        lat: r.lat,
        lon: r.lon,
        href: `/places/${r.id}`,
        details: [
          `${r.categoryLabel} · ${r.district}`,
          r.visit ? `Check-in ${r.visit.visitedLabel}` : `${r.openLabel} · ${r.priceLabel}`,
        ],
      })),
    [rows],
  );

  return (
    <>
      <div className={styles.tabs} role="group" aria-label="Danh sách trong sổ">
        <button
          type="button"
          className={styles.tab}
          aria-pressed={tab === 'want'}
          onClick={() => setTab('want')}
        >
          Muốn đi ({wantToGo.length})
        </button>
        <button
          type="button"
          className={styles.tab}
          aria-pressed={tab === 'visited'}
          onClick={() => setTab('visited')}
        >
          Đã đi ({visited.length})
        </button>
      </div>

      <div className={styles.modes} role="group" aria-label="Chế độ xem">
        <button
          type="button"
          className={styles.mode}
          aria-pressed={mode === 'list'}
          onClick={() => setMode('list')}
        >
          Danh sách
        </button>
        <button
          type="button"
          className={styles.mode}
          aria-pressed={mode === 'map'}
          onClick={() => setMode('map')}
        >
          <PinIcon size={18} />
          Bản đồ
        </button>
      </div>

      <div className={styles.layout} data-mode={mode}>
        {rows.length === 0 ? (
          <div className={styles.empty}>
            <CompassIcon size={48} className={styles.emptyIcon} />
            <h2 className={`${styles.emptyTitle} ${lora.className}`}>
              {tab === 'want' ? 'Bạn chưa lưu nơi nào' : 'Bạn chưa check-in nơi nào'}
            </h2>
            <p className={styles.emptyText}>
              {tab === 'want'
                ? 'Bấm Lưu ở trang địa điểm để thêm nơi bạn muốn ghé.'
                : 'Đến nơi đã lưu rồi bấm Check-in để ghi lại hành trình.'}
            </p>
            <Link href={EXPLORE_PATH} className={styles.pillButton}>
              <CompassIcon size={20} />
              Khám phá {stats.total} địa điểm
            </Link>
          </div>
        ) : (
          <ol className={styles.list}>
            {rows.map((r) => (
              <li key={r.id} className={styles.card}>
                <Link
                  href={`/places/${r.id}`}
                  className={styles.thumb}
                  tabIndex={-1}
                  aria-hidden="true"
                >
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
                    <CategoryIcon category={r.category} size={36} />
                  )}
                </Link>
                <div className={styles.cardBody}>
                  <Link href={`/places/${r.id}`} className={styles.cardName}>
                    {r.name}
                  </Link>
                  <span className={styles.cardMeta}>
                    <PinIcon size={16} />
                    {r.categoryLabel} · {r.district}
                  </span>
                  {r.visit ? (
                    <>
                      {r.visit.review && (
                        <>
                          <span
                            role="img"
                            className={styles.stars}
                            aria-label={`${r.visit.review.rating} trên 5 sao`}
                          >
                            {starText(r.visit.review.rating)}
                          </span>
                          {r.visit.review.body && (
                            <p className={styles.quote}>“{r.visit.review.body}”</p>
                          )}
                        </>
                      )}
                      <div className={styles.cardFoot}>
                        <span className={styles.chip}>
                          <CalendarIcon size={16} />
                          Check-in {r.visit.visitedLabel}
                        </span>
                        <ReviewDialog
                          placeId={r.id}
                          placeName={r.name}
                          visitedLabel={r.visit.visitedLabel}
                          review={r.visit.review}
                        />
                      </div>
                    </>
                  ) : (
                    <div className={styles.cardFoot}>
                      <span className={styles.badges}>
                        <span
                          className={`${appStyles.badge} ${r.open ? '' : appStyles.badgeClosed}`}
                        >
                          <ClockIcon size={16} />
                          {r.openLabel}
                        </span>
                        <span className={`${appStyles.badge} ${appStyles.badgeOutline}`}>
                          <TicketIcon size={16} />
                          {r.priceLabel}
                        </span>
                      </span>
                      <PlaceNotebookActions
                        placeId={r.id}
                        placeName={r.name}
                        signedIn
                        saved
                        visit={null}
                        variant="card"
                      />
                    </div>
                  )}
                </div>
              </li>
            ))}
          </ol>
        )}

        <div className={styles.side}>
          <div className={styles.stats}>
            <PinIcon size={40} className={styles.statsIcon} />
            <div className={styles.statsBody}>
              <p className={styles.statsText}>
                <strong>
                  Đã đi {stats.visited}/{stats.total}
                </strong>{' '}
                điểm · {stats.districts} quận
              </p>
              <div className={styles.meterRow}>
                <span
                  className={styles.meter}
                  role="progressbar"
                  aria-label="Phần địa điểm đã đi"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={stats.percent}
                >
                  <span className={styles.meterFill} style={{ width: `${stats.percent}%` }} />
                </span>
                {stats.percent}%
              </div>
            </div>
          </div>
          <PlacesMap
            points={points}
            fitKey={tab}
            ariaLabel={tab === 'want' ? 'Bản đồ nơi muốn đi' : 'Bản đồ nơi bạn đã đi'}
            className={styles.map}
          />
        </div>
      </div>
    </>
  );
}
