'use client';

import type { Candidate, TripRequest } from '@atp/shared';
import Link from 'next/link';
import { useState } from 'react';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import { CategoryIcon } from '../../CategoryIcon';
import styles from './chat.module.css';

type Choice = 'pinned' | 'dropped';

const money = new Intl.NumberFormat('vi-VN');
const isCategory = (c: string): c is Category => c in CATEGORY_LABEL;

/**
 * Xác nhận 1: người dùng bỏ hoặc ghim từng điểm Agent đề xuất. Điểm ghim đứng đầu danh sách gửi
 * đi; contract chưa có trường "ghim" nên Agent chỉ thấy thứ tự.
 */
export function CandidateList({
  request,
  candidates,
  warnings,
  disabled,
  onSchedule,
}: {
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
  disabled: boolean;
  onSchedule: (placeIds: string[]) => void;
}) {
  const [choices, setChoices] = useState<Record<string, Choice>>({});

  const toggle = (id: string, choice: Choice) =>
    setChoices((prev) => {
      const next = { ...prev };
      if (next[id] === choice) delete next[id];
      else next[id] = choice;
      return next;
    });

  const kept = candidates.filter((c) => choices[c.placeId] !== 'dropped');
  const ordered = [
    ...kept.filter((c) => choices[c.placeId] === 'pinned'),
    ...kept.filter((c) => choices[c.placeId] !== 'pinned'),
  ].map((c) => c.placeId);

  const pinned = kept.filter((c) => choices[c.placeId] === 'pinned').length;

  return (
    <section className={styles.panel} aria-labelledby="candidates-title">
      <h2 id="candidates-title" className={styles.panelTitle}>
        Điểm Agent đề xuất
      </h2>
      <ul className={styles.meta} aria-label="Yêu cầu chuyến đi">
        <li className={styles.metaChip}>{request.day}</li>
        <li className={styles.metaChip}>
          {request.start}–{request.end}
        </li>
        <li className={styles.metaChip}>{request.people} người</li>
        <li className={styles.metaChip}>
          tối đa {money.format(request.budgetPerPersonVnd)}đ/người
        </li>
        {request.interests.length > 0 && (
          <li className={styles.metaChip}>{request.interests.join(', ')}</li>
        )}
      </ul>
      {warnings.length > 0 && (
        <ul className={styles.notes}>
          {warnings.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
      )}
      <ul className={styles.cards}>
        {candidates.map((c) => {
          const choice = choices[c.placeId];
          return (
            <li
              key={c.placeId}
              className={`${styles.card} ${choice === 'dropped' ? styles.cardDropped : ''} ${
                choice === 'pinned' ? styles.cardPinned : ''
              }`}
            >
              <div className={styles.cardTop}>
                <span className={styles.score} aria-label={`Điểm phù hợp ${c.score} trên 10`}>
                  {c.score}/10
                </span>
                <div className={styles.cardActions}>
                  <button
                    type="button"
                    className={styles.toggle}
                    aria-pressed={choice === 'pinned'}
                    disabled={disabled}
                    onClick={() => toggle(c.placeId, 'pinned')}
                  >
                    <svg
                      aria-hidden="true"
                      width="16"
                      height="16"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    >
                      <path d="M12 17v5" />
                      <path d="M9 4h6l-1 6 3 4H7l3-4z" />
                    </svg>
                    Ghim
                  </button>
                  <button
                    type="button"
                    className={styles.toggle}
                    aria-pressed={choice === 'dropped'}
                    disabled={disabled}
                    onClick={() => toggle(c.placeId, 'dropped')}
                  >
                    <svg
                      aria-hidden="true"
                      width="16"
                      height="16"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    >
                      <path d="M18 6 6 18M6 6l12 12" />
                    </svg>
                    Bỏ
                  </button>
                </div>
              </div>
              <div className={styles.cardHead}>
                <span className={styles.cardIcon}>
                  {isCategory(c.category) && <CategoryIcon category={c.category} size={22} />}
                </span>
                <div className={styles.cardBody}>
                  <Link href={`/places/${c.placeId}`} className={styles.cardName}>
                    {c.name}
                  </Link>
                  <span className={styles.cardMeta}>
                    {isCategory(c.category) ? CATEGORY_LABEL[c.category] : c.category} ·{' '}
                    {c.district}
                    {c.ticketPriceVnd !== null && c.ticketPriceVnd > 0
                      ? ` · vé ${money.format(c.ticketPriceVnd)}đ`
                      : ''}
                  </span>
                </div>
              </div>
              <p className={styles.reason}>{c.reason}</p>
            </li>
          );
        })}
      </ul>
      <div className={styles.panelFoot}>
        <p className={styles.footNote}>
          {ordered.length === 0
            ? 'Giữ lại ít nhất một điểm để xếp lịch.'
            : `${ordered.length} điểm · ${pinned} đã ghim`}
        </p>
        <button
          type="button"
          className={styles.confirm}
          disabled={disabled || ordered.length === 0}
          onClick={() => onSchedule(ordered)}
        >
          Xếp lịch
        </button>
      </div>
    </section>
  );
}
