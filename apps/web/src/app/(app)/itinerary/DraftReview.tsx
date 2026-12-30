import type { ScheduleReply } from '@atp/shared';
import type { ReactNode } from 'react';
import Link from 'next/link';
import { checkedRulesLine } from '@/lib/itinerary/ruleWarnings';
import styles from './itinerary.module.css';
import { RuleWarnings } from './RuleWarnings';
import { ScheduleAdvice } from './ScheduleAdvice';
import { CostPanel, ScheduleTimeline } from './ScheduleTimeline';

/**
 * Bước 6, xác nhận lần 2 (artboard W09 "Bản nháp & chi tiêu"): lịch, món, chi phí và vi phạm còn
 * lại. Mọi số tiền lấy nguyên từ response. "Lưu lịch" gửi lịch này tới `POST /itineraries`
 * (docs/contract/itineraries.md); lịch còn vi phạm thì không lưu được, phải sửa tay trước.
 */
export function DraftReview({
  plan,
  chatHref,
  saving,
  saveLabel = 'Lưu lịch',
  progress,
  route,
  target,
  onSave,
  onEditManually,
  onPickAgain,
  onRebuild,
}: {
  plan: ScheduleReply;
  /** Cuộc chat chứa lịch này (đã nằm trong lịch sử chat). */
  chatHref: string;
  saving: boolean;
  /** Chuyến nhiều ngày, chưa tới ngày cuối: nút chính chốt ngày này rồi sang ngày sau. */
  saveLabel?: string;
  /** Các ngày đã chốt của chuyến nhiều ngày, hiện trên cột phải. */
  progress?: ReactNode;
  /** Bản đồ lộ trình (có chọn ngày nếu chuyến nhiều ngày), trên danh sách lịch. */
  route?: ReactNode;
  /** Ô "Lưu vào" (riêng mình hay một nhóm), hiện ngay trên nút lưu. */
  target?: ReactNode;
  onSave: () => void;
  /** Mở lịch này trong màn xếp thủ công để sửa giờ, món, thêm bớt điểm. */
  onEditManually: () => void;
  onPickAgain: () => void;
  onRebuild: () => void;
}) {
  const broken = !plan.complete || plan.violations.length > 0;
  const savable = !broken && plan.stops.length > 0;

  return (
    <>
      {broken ? (
        <div role="alert" className={styles.alert}>
          <strong>
            {plan.violations.length > 0
              ? `Còn ${plan.violations.length} vi phạm, đây chỉ là bản nháp`
              : 'Lịch chưa hoàn chỉnh, đây chỉ là bản nháp'}
          </strong>
          {plan.violations.length > 0 && (
            <ul>
              {plan.violations.map((v, i) => (
                <li key={`${v.rule}-${v.placeId ?? ''}-${i}`}>{v.message}</li>
              ))}
            </ul>
          )}
        </div>
      ) : plan.limitReached ? (
        <div role="alert" className={styles.alert}>
          <strong>Agent đã chạm giới hạn: lịch qua mọi luật, nhưng hãy xem kỹ trước khi lưu</strong>
          {plan.warnings.length > 0 && (
            <ul>
              {plan.warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          )}
        </div>
      ) : (
        <div role="status" className={styles.ok}>
          <strong>Lịch đạt mọi luật kiểm tra</strong>
          <span>{checkedRulesLine(plan.ruleWarnings)}</span>
        </div>
      )}
      <RuleWarnings warnings={plan.ruleWarnings} />
      <ScheduleAdvice advice={plan.advice} />

      <div className={styles.layout}>
        <section className={styles.card} aria-labelledby="draft-title">
          <h2 id="draft-title" className={styles.sr}>
            Lịch trong ngày
          </h2>
          <p className={styles.agentLine}>{plan.text}</p>
          {plan.warnings.length > 0 && (broken || !plan.limitReached) && (
            <ul className={styles.notes}>
              {plan.warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          )}
          {route}
          <ScheduleTimeline stops={plan.stops} />
        </section>

        <aside className={styles.aside}>
          {progress}
          <CostPanel cost={plan.cost} />

          <div className={styles.actions}>
            {target}
            <button
              type="button"
              className={styles.submit}
              disabled={!savable || saving}
              onClick={onSave}
            >
              {saving ? 'Đang lưu…' : saveLabel}
            </button>
            {!savable && (
              <p className={styles.footNote}>
                Lịch còn vi phạm thì chưa lưu được. Sửa thủ công để gỡ rồi lưu.
              </p>
            )}
            <button type="button" className={styles.secondary} onClick={onEditManually}>
              Sửa thủ công
            </button>
            <div className={styles.actionRow}>
              <button type="button" className={styles.secondary} onClick={onPickAgain}>
                Chọn lại điểm
              </button>
              <button type="button" className={styles.secondary} onClick={onRebuild}>
                Dựng lại
              </button>
            </div>
            <p className={styles.footNote}>
              Xác nhận lần 2/2 · Lịch này đã nằm trong <Link href={chatHref}>lịch sử chat</Link>
            </p>
          </div>
        </aside>
      </div>
    </>
  );
}
