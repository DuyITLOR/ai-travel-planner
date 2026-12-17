'use client';

import { REPORT_DETAIL_MAX, REPORT_REASONS, type ReportReason } from '@atp/shared';
import { startTransition, useActionState, useEffect, useId, useRef, useState } from 'react';
import { type ActionState, reportUser } from '@/lib/companions/actions';
import { lora } from '@/lib/fonts';
import styles from './companions.module.css';

const REASON_LABEL: Record<ReportReason, string> = {
  spam: 'Spam, quảng cáo',
  harassment: 'Quấy rối, đe doạ',
  fake_profile: 'Hồ sơ giả mạo',
  inappropriate: 'Nội dung không phù hợp',
  other: 'Lý do khác',
};

/**
 * Nút "Báo cáo" và hộp thoại báo cáo một người (docs/contract/companions.md mục 4.5): một lý do,
 * ghi chú tuỳ chọn, và "Chặn luôn người này" (bật sẵn). Gửi xong thì đóng và đưa lời cảm ơn cho
 * `onReported`: chặn luôn làm thẻ này biến mất, nên lời cảm ơn hiện ở trang, không ở đây.
 */
export function ReportDialog({
  userId,
  name,
  onReported,
}: {
  userId: string;
  name: string;
  onReported: (notice: string) => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  const [detail, setDetail] = useState('');
  // `null` clears the state, so an error from an earlier submit is gone when the dialog reopens.
  const [state, action, pending] = useActionState<ActionState, FormData | null>(
    async (prev, form) => {
      if (!form) return {};
      const next = await reportUser(prev, form);
      // Called before the revalidated page replaces this card, so the notice outlives it.
      if (next.ok && next.notice) onReported(next.notice);
      return next;
    },
    {},
  );

  useEffect(() => {
    if (state.ok) ref.current?.close();
  }, [state.ok, state.at]);

  function open() {
    setDetail('');
    startTransition(() => action(null));
    ref.current?.showModal();
  }

  return (
    <>
      <button
        type="button"
        className={styles.textButton}
        onClick={open}
        aria-label={`Báo cáo ${name}`}
      >
        Báo cáo
      </button>
      <dialog ref={ref} className={styles.dialog} aria-labelledby={titleId}>
        <form action={action} className={styles.dialogForm}>
          <input type="hidden" name="userId" value={userId} />
          <div className={styles.dialogHead}>
            <h2 id={titleId} className={`${styles.dialogTitle} ${lora.className}`}>
              Báo cáo {name}
            </h2>
            <button
              type="button"
              className={styles.close}
              aria-label="Đóng"
              onClick={() => ref.current?.close()}
            >
              ×
            </button>
          </div>

          <fieldset
            className={styles.reasonGroup}
            aria-describedby={state.error ? errorId : undefined}
          >
            <legend className={styles.legend}>Lý do</legend>
            {REPORT_REASONS.map((r) => (
              <label key={r} className={styles.radio}>
                <input type="radio" name="reason" value={r} required />
                {REASON_LABEL[r]}
              </label>
            ))}
          </fieldset>

          <label className={styles.field}>
            <span className={styles.legend}>Ghi chú (tuỳ chọn)</span>
            <textarea
              name="detail"
              value={detail}
              onChange={(e) => setDetail(e.target.value)}
              maxLength={REPORT_DETAIL_MAX}
              placeholder="Kể ngắn điều đã xảy ra…"
              className={styles.textarea}
              aria-describedby={state.error ? errorId : undefined}
            />
            <span className={styles.counter} aria-hidden="true">
              {detail.length}/{REPORT_DETAIL_MAX}
            </span>
          </label>

          <label className={styles.checkbox}>
            <input type="checkbox" name="block" defaultChecked />
            Chặn luôn người này
          </label>

          {state.error && (
            <p id={errorId} role="alert" className={styles.error}>
              {state.error}
            </p>
          )}

          <div className={styles.dialogActions}>
            <button
              type="button"
              className={styles.outlineButton}
              onClick={() => ref.current?.close()}
            >
              Huỷ
            </button>
            <button type="submit" className={styles.pillButton} disabled={pending}>
              {pending ? 'Đang gửi…' : 'Gửi báo cáo'}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
