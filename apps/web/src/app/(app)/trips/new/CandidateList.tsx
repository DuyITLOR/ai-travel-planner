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

  return (
    <section className={styles.panel} aria-labelledby="candidates-title">
      <h2 id="candidates-title" className={styles.panelTitle}>
        Điểm Agent đề xuất
      </h2>
      <p className={styles.summary}>
        {request.day} · {request.start}–{request.end} · {request.people} người · tối đa{' '}
        {money.format(request.budgetPerPersonVnd)}đ mỗi người
        {request.interests.length > 0 && ` · ${request.interests.join(', ')}`}
      </p>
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
                <span className={styles.score} aria-label={`Điểm phù hợp ${c.score} trên 10`}>
                  {c.score}/10
                </span>
              </div>
              <p className={styles.reason}>{c.reason}</p>
              <div className={styles.cardActions}>
                <button
                  type="button"
                  className={styles.toggle}
                  aria-pressed={choice === 'pinned'}
                  disabled={disabled}
                  onClick={() => toggle(c.placeId, 'pinned')}
                >
                  Ghim
                </button>
                <button
                  type="button"
                  className={styles.toggle}
                  aria-pressed={choice === 'dropped'}
                  disabled={disabled}
                  onClick={() => toggle(c.placeId, 'dropped')}
                >
                  Bỏ
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      <button
        type="button"
        className={styles.confirm}
        disabled={disabled || ordered.length === 0}
        onClick={() => onSchedule(ordered)}
      >
        Xếp lịch ({ordered.length} điểm)
      </button>
      {ordered.length === 0 && (
        <p className={styles.summary}>Giữ lại ít nhất một điểm để xếp lịch.</p>
      )}
    </section>
  );
}
