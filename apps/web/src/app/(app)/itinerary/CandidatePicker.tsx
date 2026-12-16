'use client';

import type { Candidate, TripRequest } from '@atp/shared';
import Link from 'next/link';
import { useState } from 'react';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import type { Choice, Choices, Chosen } from '@/lib/agent/history';
import { weekdayName } from '@/lib/itinerary/request';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import { interestLabel } from '@/lib/profile/labels';
import styles from './itinerary.module.css';

const money = new Intl.NumberFormat('vi-VN');
const isCategory = (c: string): c is Category => c in CATEGORY_LABEL;
const PLACE_LABEL: Record<string, string | undefined> = {
  indoor: 'trong nhà',
  outdoor: 'ngoài trời',
};

function meta(c: Candidate): string {
  const parts = [isCategory(c.category) ? CATEGORY_LABEL[c.category] : c.category, c.district];
  const where = PLACE_LABEL[c.indoorOutdoor];
  if (where) parts.push(where);
  if (c.ticketPriceVnd !== null && c.ticketPriceVnd > 0) {
    parts.push(`vé ${money.format(c.ticketPriceVnd)}đ`);
  }
  return parts.filter(Boolean).join(' · ');
}

/**
 * Bước 3, xác nhận lần 1 (artboard W08 "Chọn điểm và khung ngày"): ghim hoặc bỏ từng điểm Agent
 * chấm, rồi dựng lịch trên các điểm giữ lại (docs/contract/agent.md 4.2). Ghim chỉ được lưu và hiện
 * lại, contract chưa bảo đảm điểm ghim có trong lịch, nên màn này không hứa điều đó.
 */
export function CandidatePicker({
  agentText,
  request,
  candidates,
  warnings,
  limitReached,
  initialChoices,
  onConfirm,
  onEdit,
  onRegenerate,
}: {
  agentText: string;
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
  /** Lượt chấm điểm đã chạm giới hạn (12 lần gọi tool hoặc 90 giây, agent.md 4.1): cảnh báo đỏ. */
  limitReached: boolean;
  initialChoices: Choices;
  onConfirm: (chosen: Chosen, choices: Choices) => void;
  /** Về form; nhận các lựa chọn hiện tại để quay lại đúng như lúc rời đi. */
  onEdit: (choices: Choices) => void;
  onRegenerate: () => void;
}) {
  const [choices, setChoices] = useState<Choices>(initialChoices);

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
  const dayName = weekdayName(request.day);
  const [y, mo, d] = request.day.split('-');
  const date = y && mo && d ? `${d}/${mo}/${y}` : request.day;
  // Mức mỗi người thật sự: phần chia đều, nhưng không quá cap thấp nhất của một thành viên.
  const lowestCap = request.memberCapsVnd?.length ? Math.min(...request.memberCapsVnd) : null;
  const perPerson =
    lowestCap === null
      ? request.budgetPerPersonVnd
      : Math.min(request.budgetPerPersonVnd, lowestCap);

  return (
    <div className={styles.layout}>
      <section className={styles.picker} aria-labelledby="picker-title">
        <div className={styles.pickerHead}>
          <h2 id="picker-title" className={styles.sectionTitle}>
            Điểm phù hợp nhất
          </h2>
          <span className={styles.help}>
            Giữ {kept} · đã ghim {chosen.pinnedIds.length} · đã bỏ {chosen.droppedIds.length}
          </span>
        </div>
        {limitReached && (
          <div role="alert" className={styles.alert}>
            <strong>Agent dừng sớm vì chạy quá lâu</strong>
            <span>
              Danh sách dưới đây có thể chưa sát yêu cầu, bạn xem kỹ, bỏ hay ghim điểm trước khi xác
              nhận. Bước dựng lịch sẽ có ít thời gian hơn.
            </span>
          </div>
        )}
        <ul className={styles.cards}>
          {candidates.map((c) => {
            const choice = choices[c.placeId];
            if (choice === 'dropped') {
              return (
                <li key={c.placeId} className={styles.cardGone}>
                  <span>Đã bỏ: {c.name}</span>
                  <button
                    type="button"
                    className={styles.textButton}
                    onClick={() => toggle(c.placeId, 'dropped')}
                  >
                    Hoàn tác
                  </button>
                </li>
              );
            }
            const pinned = choice === 'pinned';
            return (
              <li key={c.placeId} className={styles.cand} data-pinned={pinned ? '' : undefined}>
                {c.addedByServer ? (
                  // Agent không chấm điểm này: server thêm cho đủ 8 điểm (agent.md mục 4.1).
                  <span className={styles.score} data-added="">
                    Thêm<span className={styles.sr}> bởi server, Agent chưa chấm điểm</span>
                  </span>
                ) : (
                  <span className={styles.score}>
                    <span className={styles.sr}>Điểm phù hợp </span>
                    {c.score}
                    <span className={styles.sr}> trên 10</span>
                  </span>
                )}
                <div className={styles.candBody}>
                  <Link href={`/places/${c.placeId}`} className={styles.candName}>
                    {c.name}
                  </Link>
                  <span className={styles.candMeta}>{meta(c)}</span>
                  <span className={styles.candReason}>{c.reason}</span>
                </div>
                <div className={styles.candActions}>
                  <button
                    type="button"
                    className={styles.iconButton}
                    aria-pressed={pinned}
                    aria-label={`Ghim ${c.name}`}
                    onClick={() => toggle(c.placeId, 'pinned')}
                  >
                    <svg
                      aria-hidden="true"
                      width="20"
                      height="20"
                      viewBox="0 0 24 24"
                      fill={pinned ? 'currentColor' : 'none'}
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    >
                      <path d="M9 4h6l-1 6 3 3H7l3-3z" />
                      <path d="M12 13v7" />
                    </svg>
                  </button>
                  <button
                    type="button"
                    className={styles.iconButton}
                    aria-label={`Bỏ ${c.name}`}
                    onClick={() => toggle(c.placeId, 'dropped')}
                  >
                    <svg
                      aria-hidden="true"
                      width="20"
                      height="20"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                    >
                      <path d="M6 6l12 12M18 6 6 18" />
                    </svg>
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
      </section>

      <aside className={styles.aside}>
        <section className={styles.agentNote} aria-label="Agent nói">
          <SparkleIcon size={20} />
          <p>{agentText}</p>
        </section>

        <section className={styles.panel} aria-labelledby="request-title">
          <h2 id="request-title" className={styles.panelTitle}>
            Yêu cầu Agent hiểu
          </h2>
          <dl className={styles.facts}>
            <div>
              <dt>Ngày</dt>
              <dd>
                {dayName ? `${dayName}, ` : ''}
                {date}
              </dd>
            </div>
            <div>
              <dt>Khung giờ</dt>
              <dd>
                {request.start} – {request.end}
              </dd>
            </div>
            <div>
              <dt>Số người</dt>
              <dd>{request.people} người</dd>
            </div>
            {request.groupBudgetVnd !== undefined && (
              <div>
                <dt>Ngân sách cả nhóm</dt>
                <dd>{money.format(request.groupBudgetVnd)}đ</dd>
              </div>
            )}
            <div>
              <dt>Mỗi người tối đa</dt>
              <dd>{money.format(perPerson)}đ</dd>
            </div>
          </dl>
          {lowestCap !== null && lowestCap < request.budgetPerPersonVnd && (
            <p className={styles.factNote}>
              Chia đều là {money.format(request.budgetPerPersonVnd)}đ mỗi người, nhưng trong nhóm có
              người chỉ chi được {money.format(lowestCap)}đ nên lịch theo mức này.
            </p>
          )}
          {request.interests.length > 0 && (
            <div className={styles.factInterests}>
              <span>Sở thích</span>
              <ul>
                {request.interests.map((code) => (
                  <li key={code}>{interestLabel(code)}</li>
                ))}
              </ul>
            </div>
          )}
          {warnings.length > 0 && (
            <div className={styles.asked}>
              <strong>Ghi chú của Agent</strong>
              {warnings.map((w) => (
                <span key={w}>{w}</span>
              ))}
            </div>
          )}
        </section>

        <div className={styles.actions}>
          <button
            type="button"
            className={styles.submit}
            disabled={kept === 0}
            onClick={() => onConfirm(chosen, choices)}
          >
            Xác nhận, dựng lịch
          </button>
          <div className={styles.actionRow}>
            <button type="button" className={styles.secondary} onClick={() => onEdit(choices)}>
              Sửa yêu cầu
            </button>
            <button type="button" className={styles.secondary} onClick={onRegenerate}>
              Tạo lại
            </button>
          </div>
          <p className={styles.footNote}>
            {kept === 0
              ? 'Giữ lại ít nhất một điểm để dựng lịch.'
              : 'Xác nhận lần 1/2 · Chưa có gì được lưu hay chia sẻ'}
          </p>
        </div>
      </aside>
    </div>
  );
}
