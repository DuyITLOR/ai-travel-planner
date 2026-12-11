'use client';

import { REVIEW_BODY_MAX } from '@atp/shared';
import { startTransition, useActionState, useEffect, useId, useRef, useState } from 'react';
import { CalendarIcon } from '@/components/icons/CalendarIcon';
import { lora } from '@/lib/fonts';
import appStyles from '../app.module.css';
import { type ActionState, submitReview } from './actions';
import styles from './notebook.module.css';

const RATINGS = [1, 2, 3, 4, 5] as const;

/**
 * Nút "Viết review" (hoặc "Sửa review") và hộp thoại chấm 1–5 sao cho một nơi đã check-in
 * (artboard so-dia-diem-2). Gửi xong thì đóng; lỗi hiện ngay trong hộp thoại.
 */
export function ReviewDialog({
  placeId,
  placeName,
  visitedLabel,
  review,
}: {
  placeId: string;
  placeName: string;
  /** Ngày check-in đã định dạng, vd "08/12/2026". */
  visitedLabel: string;
  review: { rating: number; body: string | null } | null;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  const [rating, setRating] = useState(review?.rating ?? 0);
  const [body, setBody] = useState(review?.body ?? '');
  // `null` clears the state, so an error from an earlier submit is gone when the dialog reopens.
  const [state, action, pending] = useActionState<ActionState, FormData | null>(
    (prev, form) => (form ? submitReview(prev, form) : {}),
    {},
  );

  useEffect(() => {
    if (state.ok) ref.current?.close();
  }, [state.ok, state.at]);

  function open() {
    setRating(review?.rating ?? 0);
    setBody(review?.body ?? '');
    startTransition(() => action(null));
    ref.current?.showModal();
  }

  return (
    <>
      <button
        type="button"
        className={styles.outlineButton}
        onClick={open}
        aria-label={`${review ? 'Sửa review' : 'Viết review'} ${placeName}`}
      >
        {review ? 'Sửa review' : 'Viết review'}
      </button>
      <dialog ref={ref} className={styles.dialog} aria-labelledby={titleId}>
        <form action={action} className={styles.dialogForm}>
          <input type="hidden" name="placeId" value={placeId} />
          <div className={styles.dialogHead}>
            <h2 id={titleId} className={`${styles.dialogTitle} ${lora.className}`}>
              Review {placeName}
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

          <fieldset className={styles.starRow} aria-describedby={state.error ? errorId : undefined}>
            <legend className={appStyles.sr}>Số sao</legend>
            {RATINGS.map((n) => (
              <label key={n} className={styles.star} data-on={n <= rating}>
                <input
                  type="radio"
                  name="rating"
                  value={n}
                  checked={n === rating}
                  onChange={() => setRating(n)}
                  className={appStyles.sr}
                />
                <span aria-hidden="true">★</span>
                <span className={appStyles.sr}>{n} sao</span>
              </label>
            ))}
          </fieldset>

          <label className={styles.field}>
            <span className={appStyles.sr}>Nhận xét (tuỳ chọn)</span>
            <textarea
              name="body"
              value={body}
              onChange={(e) => setBody(e.target.value)}
              maxLength={REVIEW_BODY_MAX}
              placeholder="Chia sẻ cảm nhận của bạn về địa điểm này… (Không gian, trải nghiệm, dịch vụ, giá vé, …)"
              className={styles.textarea}
              aria-describedby={state.error ? errorId : undefined}
            />
            <span className={styles.counter} aria-hidden="true">
              {body.length}/{REVIEW_BODY_MAX}
            </span>
          </label>

          <p className={styles.hint}>
            <CalendarIcon size={18} />
            Bạn đã check-in ngày {visitedLabel}
          </p>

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
            <button type="submit" className={styles.pillButton} disabled={pending || rating === 0}>
              {pending ? 'Đang gửi…' : 'Gửi review'}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
