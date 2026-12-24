'use client';

import { ADMIN_NOTE_MAX } from '@atp/shared';
import { useActionState, useId, useState } from 'react';
import { type AdminActionState, reviewApplication, reviewPost } from '@/lib/admin/actions';
import styles from './admin.module.css';

/**
 * Duyệt hoặc từ chối một bài quảng bá hay một đơn doanh nghiệp (mục 5.3, 5.5). "Từ chối" mở ô lý
 * do bắt buộc; bấm xác nhận mới gửi. Xong thì trang tải lại và mục này rời tab "Chờ duyệt".
 */
export function ReviewForm({ target, id }: { target: 'post' | 'application'; id: string }) {
  const [state, dispatch, pending] = useActionState<AdminActionState, FormData>(
    target === 'post' ? reviewPost : reviewApplication,
    {},
  );
  const [rejecting, setRejecting] = useState(false);
  const noteId = useId();
  const errorId = useId();

  return (
    <form action={dispatch} className={styles.review}>
      <input type="hidden" name={target === 'post' ? 'postId' : 'applicationId'} value={id} />
      <input type="hidden" name="decision" value={rejecting ? 'reject' : 'approve'} />
      {rejecting && (
        <label htmlFor={noteId} className={styles.field}>
          Lý do từ chối (người gửi sẽ thấy)
          <textarea
            id={noteId}
            name="note"
            required
            rows={3}
            maxLength={ADMIN_NOTE_MAX}
            className={styles.input}
            aria-describedby={state.error ? errorId : undefined}
          />
        </label>
      )}
      <div className={styles.actions}>
        {rejecting ? (
          <>
            <button
              type="submit"
              className={`${styles.button} ${styles.danger}`}
              disabled={pending}
            >
              {pending ? 'Đang lưu…' : 'Xác nhận từ chối'}
            </button>
            <button
              type="button"
              className={styles.button}
              disabled={pending}
              onClick={() => setRejecting(false)}
            >
              Huỷ
            </button>
          </>
        ) : (
          <>
            <button
              type="submit"
              className={`${styles.button} ${styles.primary}`}
              disabled={pending}
            >
              {pending ? 'Đang lưu…' : 'Duyệt'}
            </button>
            <button
              type="button"
              className={`${styles.button} ${styles.danger}`}
              disabled={pending}
              onClick={() => setRejecting(true)}
            >
              Từ chối
            </button>
          </>
        )}
      </div>
      {state.error && (
        <p id={errorId} role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
    </form>
  );
}
