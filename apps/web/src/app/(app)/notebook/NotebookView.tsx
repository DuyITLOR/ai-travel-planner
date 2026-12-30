'use client';

import Link from 'next/link';
import { useMemo, useState } from 'react';
import { BookmarkIcon } from '@/components/icons/BookmarkIcon';
import { BuildingIcon } from '@/components/icons/BuildingIcon';
import { CalendarIcon } from '@/components/icons/CalendarIcon';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { CompassIcon } from '@/components/icons/CompassIcon';
import { PinIcon } from '@/components/icons/PinIcon';
import { TicketIcon } from '@/components/icons/TicketIcon';
import { JourneyReplay, type JourneyStop } from '@/components/JourneyReplay';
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
import { ShareJourney } from './ShareJourney';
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
 * Dải tóm tắt (muốn đi, đã đi/tổng, số quận), thanh chuyển Muốn đi / Đã đi, rồi danh sách bên
 * trái và bản đồ dính bên phải (artboard so-dia-diem-1, -2); màn hẹp chuyển Danh sách / Bản đồ
 * (so-dia-diem-4).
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

  // Api trả nơi mới check-in trước; hành trình phát từ nơi đầu tiên.
  const journey = visited
    .flatMap((r): JourneyStop[] => (r.visit ? [{ ...r, visitedLabel: r.visit.visitedLabel }] : []))
    .reverse();

  return (
    <>
      <section className={styles.overview} aria-label="Tóm tắt sổ địa điểm">
        <div className={styles.tile}>
          <span className={styles.tileIcon} aria-hidden="true">
            <BookmarkIcon size={22} />
          </span>
          <span className={styles.tileText}>
            <strong className={styles.tileValue}>{wantToGo.length}</strong>
            <span className={styles.tileLabel}>nơi muốn đi</span>
          </span>
        </div>
        <div className={`${styles.tile} ${styles.tileWide}`}>
          <span className={styles.tileIcon} aria-hidden="true">
            <PinIcon size={22} />
          </span>
          <span className={styles.tileText}>
            <strong className={styles.tileValue}>
              {stats.visited}
              <span className={styles.tileTotal}>/{stats.total}</span>
            </strong>
            <span className={styles.tileLabel}>địa điểm đã đi · {stats.percent}%</span>
          </span>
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
        </div>
        <div className={styles.tile}>
          <span className={styles.tileIcon} aria-hidden="true">
            <BuildingIcon size={22} />
          </span>
          <span className={styles.tileText}>
            <strong className={styles.tileValue}>{stats.districts}</strong>
            <span className={styles.tileLabel}>quận đã ghé</span>
          </span>
        </div>
      </section>

      <div className={styles.toolbar}>
        <div className={styles.tabs} role="group" aria-label="Danh sách trong sổ">
          <button
            type="button"
            className={styles.tab}
            aria-pressed={tab === 'want'}
            onClick={() => setTab('want')}
          >
            <BookmarkIcon size={18} />
            Muốn đi
            <span className={styles.count}>{wantToGo.length}</span>
          </button>
          <button
            type="button"
            className={styles.tab}
            aria-pressed={tab === 'visited'}
            onClick={() => setTab('visited')}
          >
            <PinIcon size={18} />
            Đã đi
            <span className={styles.count}>{visited.length}</span>
          </button>
        </div>

        {tab === 'visited' && journey.length > 1 && (
          <div className={styles.journeyActions}>
            <ShareJourney stops={journey} />
            <JourneyReplay stops={journey} />
          </div>
        )}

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
            Bản đồ
          </button>
        </div>
      </div>

      <div className={styles.layout} data-mode={mode}>
        {rows.length === 0 ? (
          <div className={styles.empty}>
            <span className={styles.emptyIcon} aria-hidden="true">
              {tab === 'want' ? <BookmarkIcon size={32} /> : <PinIcon size={32} />}
            </span>
            <h2 className={`${styles.emptyTitle} ${lora.className}`}>
              {tab === 'want' ? 'Chưa có nơi nào muốn đi' : 'Chưa check-in nơi nào'}
            </h2>
            <p className={styles.emptyText}>
              {tab === 'want'
                ? 'Bấm biểu tượng Lưu trên thẻ địa điểm ở trang Khám phá để thêm vào đây.'
                : 'Tới nơi đã lưu rồi bấm Check-in để ghi lại hành trình của bạn.'}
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
                  <div className={styles.cardHead}>
                    <Link href={`/places/${r.id}`} className={styles.cardName}>
                      {r.name}
                    </Link>
                    <span className={styles.cardMeta}>
                      {r.categoryLabel} · {r.district}
                    </span>
                  </div>

                  {r.visit ? (
                    <>
                      {r.visit.review ? (
                        <div className={styles.reviewNote}>
                          <span
                            role="img"
                            className={styles.stars}
                            aria-label={`${r.visit.review.rating} trên 5 sao`}
                          >
                            {starText(r.visit.review.rating)}
                          </span>
                          {r.visit.review.body && (
                            <p className={styles.quote}>{r.visit.review.body}</p>
                          )}
                        </div>
                      ) : r.visit.note ? (
                        <p className={styles.visitNote}>{r.visit.note}</p>
                      ) : null}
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
                    <>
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
                      <div className={styles.cardFoot}>
                        <PlaceNotebookActions
                          placeId={r.id}
                          placeName={r.name}
                          signedIn
                          saved
                          visit={null}
                          variant="card"
                        />
                      </div>
                    </>
                  )}
                </div>
              </li>
            ))}
          </ol>
        )}

        <PlacesMap
          points={points}
          fitKey={tab}
          ariaLabel={tab === 'want' ? 'Bản đồ nơi muốn đi' : 'Bản đồ nơi bạn đã đi'}
          className={styles.map}
        />
      </div>
    </>
  );
}
