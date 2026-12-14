'use client';

import type { Candidate, TripRequest } from '@atp/shared';
import Link from 'next/link';
import { useState } from 'react';
import type { Choice, Choices, Chosen } from '@/lib/agent/history';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import { CategoryIcon } from '../../CategoryIcon';
import styles from './chat.module.css';

const money = new Intl.NumberFormat('vi-VN');
const isCategory = (c: string): c is Category => c in CATEGORY_LABEL;

/**
 * Xác nhận 1: người dùng bỏ hoặc ghim từng điểm Agent đề xuất. Xếp lịch gửi điểm giữ lại theo thứ
 * tự trên thẻ, kèm điểm ghim và điểm bỏ (docs/contract/agent.md 4.2); ghim chỉ để lưu và hiện lại.
 * `initialChoices`: ghim/bỏ của lần Xếp lịch đã lưu, khi mở lại cuộc (4.7).
 */
export function CandidateList({
  request,
  candidates,
  warnings,
  limitReached,
  disabled,
  initialChoices,
  onSchedule,
}: {
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
  /** Lượt đã chạm giới hạn (12 lần gọi tool hoặc 90 giây, agent.md 4.1): cảnh báo đỏ. */
  limitReached: boolean;
  disabled: boolean;
  initialChoices?: Choices;
  onSchedule: (chosen: Chosen) => void;
}) {
  const [choices, setChoices] = useState<Choices>(() => ({ ...initialChoices }));

  const toggle = (id: string, choice: Choice) =>
    setChoices((prev) => {
      const next = { ...prev };
      if (next[id] === choice) delete next[id];
      else next[id] = choice;
      return next;
    });

  const having = (choice: Choice) =>
    candidates.filter((c) => choices[c.placeId] === choice).map((c) => c.placeId);
  const chosen: Chosen = {
    placeIds: candidates.filter((c) => choices[c.placeId] !== 'dropped').map((c) => c.placeId),
    pinnedIds: having('pinned'),
    droppedIds: having('dropped'),
  };
  const kept = chosen.placeIds.length;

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
      {limitReached && (
        <div role="alert" className={styles.danger}>
          <svg
            aria-hidden="true"
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            className={styles.dangerIcon}
          >
            <path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" />
            <path d="M12 9v4M12 17h.01" />
          </svg>
          <div className={styles.dangerBody}>
            <strong>
              Agent đã chạm giới hạn khi chọn điểm: hãy xem kỹ danh sách. Bước xếp lịch chỉ còn phần
              giới hạn chưa dùng.
            </strong>
          </div>
        </div>
      )}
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
                {c.addedByServer ? (
                  // Agent không chấm điểm này: server thêm cho đủ 8 điểm (agent.md mục 4.1).
                  <span className={styles.score} aria-label="Server thêm, Agent chưa chấm điểm">
                    Server thêm
                  </span>
                ) : (
                  <span className={styles.score} aria-label={`Điểm phù hợp ${c.score} trên 10`}>
                    {c.score}/10
                  </span>
                )}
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
          {kept === 0
            ? 'Giữ lại ít nhất một điểm để xếp lịch.'
            : `${kept} điểm · ${chosen.pinnedIds.length} đã ghim`}
        </p>
        <button
          type="button"
          className={styles.confirm}
          disabled={disabled || kept === 0}
          onClick={() => onSchedule(chosen)}
        >
          Xếp lịch
        </button>
      </div>
    </section>
  );
}
