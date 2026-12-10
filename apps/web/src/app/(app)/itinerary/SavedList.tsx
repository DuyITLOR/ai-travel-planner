import type { ItinerarySummary } from '@atp/shared';
import Link from 'next/link';
import { formatUpdatedAt } from '@/lib/agent/history';
import { itineraryHref } from '@/lib/itinerary/api';
import { weekdayName } from '@/lib/itinerary/request';
import styles from './itinerary.module.css';

const SOURCE_LABEL: Record<string, string> = { agent: 'Agent lập', manual: 'Tự xếp' };

/** Các lịch đã lưu của người dùng (docs/contract/itineraries.md 4.3), sửa gần nhất trước. */
export function SavedList({ itineraries }: { itineraries: ItinerarySummary[] }) {
  return (
    <section className={styles.saved} aria-labelledby="saved-title">
      <h2 id="saved-title" className={styles.sectionTitle}>
        Lịch đã lưu
      </h2>
      {itineraries.length === 0 ? (
        <p className={styles.help}>
          Bạn chưa lưu lịch nào. Lịch Agent dựng hay lịch bạn tự xếp sẽ nằm ở đây sau khi bấm Lưu
          lịch.
        </p>
      ) : (
        <ul className={styles.savedList}>
          {itineraries.map((it) => (
            <li key={it.id}>
              <Link href={itineraryHref(it.id)} className={styles.savedItem}>
                <strong>{it.title}</strong>
                <span>
                  {[
                    `${weekdayName(it.day) ?? ''} ${it.day}`.trim() +
                      (it.dayCount > 1 ? ` · ${it.dayCount} ngày` : ''),
                    `${it.start}–${it.end}`,
                    `${it.people} người`,
                    `${it.stopCount} điểm`,
                  ].join(' · ')}
                </span>
                <span className={styles.savedMeta}>
                  {/* Mã nguồn lạ (contract mục 5) hiện nguyên mã. */}
                  <em className={styles.badgeSoft}>{SOURCE_LABEL[it.source] ?? it.source}</em>
                  Lưu lúc {formatUpdatedAt(it.updatedAt)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
