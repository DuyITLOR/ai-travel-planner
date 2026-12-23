'use client';

import { ADMIN_NOTE_MAX } from '@atp/shared';
import { useActionState, useId } from 'react';
import { type AdminActionState, reviewReport } from '@/lib/admin/actions';
import styles from './admin.module.css';

/**
 * Xử lý một báo cáo (mục 5.9): "Đã xử lý" kèm tuỳ chọn ẩn người bị báo khỏi gợi ý bạn đồng hành,
 * hoặc "Bỏ qua" (không bao giờ ẩn). Ghi chú không bắt buộc.
 */
export function ReportReviewForm({
  reportId,
  alreadyHidden,
}: {
  reportId: string;
  alreadyHidden: boolean;
}) {
  const [state, dispatch, pending] = useActionState<AdminActionState, FormData>(reviewReport, {});
  const noteId = useId();
  const errorId = useId();

  const submit = (decision: 'resolve' | 'dismiss') => (form: FormData) => {
    form.set('decision', decision);
    if (decision === 'dismiss') form.delete('hideProfile');
    dispatch(form);
  };

  return (
    <form action={submit('resolve')} className={styles.review}>
      <input type="hidden" name="reportId" value={reportId} />
      {!alreadyHidden && (
        <label className={styles.check}>
          <input type="checkbox" name="hideProfile" />
          Ẩn người này khỏi gợi ý và tìm kiếm bạn đồng hành
        </label>
      )}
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
