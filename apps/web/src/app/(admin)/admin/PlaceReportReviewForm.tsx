'use client';

import { ADMIN_NOTE_MAX } from '@atp/shared';
import { useActionState, useId } from 'react';
import { type AdminActionState, reviewPlaceReport } from '@/lib/admin/actions';
import styles from './admin.module.css';

/**
 * Đánh dấu một báo cáo địa điểm đã xử lý hoặc bỏ qua (mục 5.12). Không sửa địa điểm: admin tự sửa
 * trong database.
 */
export function PlaceReportReviewForm({ reportId }: { reportId: string }) {
  const [state, dispatch, pending] = useActionState<AdminActionState, FormData>(
    reviewPlaceReport,
    {},
  );
  const noteId = useId();
  const errorId = useId();

  const submit = (decision: 'resolve' | 'dismiss') => (form: FormData) => {
    form.set('decision', decision);
    dispatch(form);
  };

  return (
    <form action={submit('resolve')} className={styles.review}>
      <input type="hidden" name="reportId" value={reportId} />
      <label htmlFor={noteId} className={styles.field}>
        Ghi chú (không bắt buộc)
        <textarea
          id={noteId}
          name="note"
          rows={2}
          maxLength={ADMIN_NOTE_MAX}
          className={styles.input}
          aria-describedby={state.error ? errorId : undefined}
        />
      </label>
      <div className={styles.actions}>
        <button type="submit" className={`${styles.button} ${styles.primary}`} disabled={pending}>
          {pending ? 'Đang lưu…' : 'Đã xử lý'}
        </button>
        <button
          type="submit"
          formAction={submit('dismiss')}
          className={styles.button}
          disabled={pending}
        >
          Bỏ qua
        </button>
      </div>
      {state.error && (
        <p id={errorId} role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
    </form>
  );
}
