'use client';

import { ADMIN_NOTE_MAX, PLACE_REPORT_REASONS } from '@atp/shared';
import { startTransition, useActionState, useEffect, useId, useRef, useState } from 'react';
import { lora } from '@/lib/fonts';
import { type PlaceReportState, reportPlace } from '@/lib/places/reportActions';
import { PLACE_REPORT_REASON_LABEL as REASON_LABEL } from '@/lib/places/reportReasons';
import styles from './notebookActions.module.css';

/**
 * Nút "Báo sai thông tin" và hộp thoại báo một địa điểm sai (docs/contract/admin.md mục 4.3): một
 * lỗi và ghi chú. Admin xem ở /admin/reports rồi tự sửa dữ liệu. Chỉ hiện cho người đã đăng nhập.
 * `itineraryId`: báo từ một lịch đã lưu ("Báo từ một lịch"), admin lần ra lượt Agent đã dựng lịch.
 */
export function PlaceReportDialog({
  placeId,
  placeName,
  itineraryId,
}: {
  placeId: string;
  placeName: string;
  itineraryId?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  const [reason, setReason] = useState('');
  const [detail, setDetail] = useState('');
  // `null` clears the state, so an earlier error or thank-you is gone when the dialog reopens.
  const [state, action, pending] = useActionState<PlaceReportState, FormData | null>(
    (prev, form) => (form ? reportPlace(prev, form) : {}),
    {},
  );

  useEffect(() => {
    if (state.ok) ref.current?.close();
  }, [state.ok, state.at]);

  function open() {
    setReason('');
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
        aria-label={`Báo sai thông tin ${placeName}`}
      >
        Báo sai thông tin
      </button>
      {state.ok && (
        <p role="status" className={styles.sent}>
          Đã gửi cho quản trị viên. Cảm ơn bạn.
        </p>
      )}
      <dialog ref={ref} className={styles.dialog} aria-labelledby={titleId}>
        {/* onSubmit, không phải `action`: React xoá trắng form sau mỗi action, nên gửi hỏng sẽ mất
            lỗi đã chọn. */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const form = new FormData(e.currentTarget);
            startTransition(() => action(form));
          }}
          className={styles.dialogForm}
        >
          <input type="hidden" name="placeId" value={placeId} />
          {itineraryId && <input type="hidden" name="itineraryId" value={itineraryId} />}
          <div className={styles.dialogHead}>
            <h2 id={titleId} className={`${styles.dialogTitle} ${lora.className}`}>
              Báo sai thông tin {placeName}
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
            <legend className={styles.legend}>Thông tin nào sai?</legend>
            {PLACE_REPORT_REASONS.map((r) => (
              <label key={r} className={styles.radio}>
                <input
                  type="radio"
                  name="reason"
                  value={r}
                  checked={reason === r}
                  onChange={() => setReason(r)}
                  required
                />
                {REASON_LABEL[r]}
              </label>
            ))}
          </fieldset>

          <label className={styles.field}>
            <span className={styles.legend}>
              Ghi chú {reason === 'other' ? '(bắt buộc)' : '(tuỳ chọn)'}
            </span>
            <textarea
              name="detail"
              value={detail}
              onChange={(e) => setDetail(e.target.value)}
              maxLength={ADMIN_NOTE_MAX}
              required={reason === 'other'}
              placeholder="Thông tin đúng là gì? Ví dụ: vé giờ là 80.000đ"
              className={styles.textarea}
              aria-describedby={state.error ? errorId : undefined}
            />
            <span className={styles.counter} aria-hidden="true">
              {detail.length}/{ADMIN_NOTE_MAX}
            </span>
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
