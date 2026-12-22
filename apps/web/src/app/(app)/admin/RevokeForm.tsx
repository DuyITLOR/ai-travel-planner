'use client';

import { useActionState, useState } from 'react';
import { type AdminActionState, revokeBusiness } from '@/lib/admin/actions';
import styles from './admin.module.css';

/** Thu hồi quyền doanh nghiệp (mục 5.7), có bước xác nhận. Bài cũ của họ giữ nguyên. */
export function RevokeForm({ userId, name }: { userId: string; name: string }) {
  const [state, dispatch, pending] = useActionState<AdminActionState, FormData>(revokeBusiness, {});
  const [confirming, setConfirming] = useState(false);

  return (
    <form action={dispatch} className={styles.actions}>
      <input type="hidden" name="userId" value={userId} />
      {confirming ? (
        <>
          <button type="submit" className={`${styles.button} ${styles.danger}`} disabled={pending}>
            {pending ? 'Đang thu hồi…' : `Xác nhận thu hồi ${name}`}
          </button>
          <button
            type="button"
            className={styles.button}
            disabled={pending}
            onClick={() => setConfirming(false)}
          >
            Huỷ
          </button>
        </>
      ) : (
        <button
          type="button"
          className={`${styles.button} ${styles.danger}`}
          onClick={() => setConfirming(true)}
        >
          Thu hồi
        </button>
      )}
      {state.error && (
        <p role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
    </form>
  );
}
