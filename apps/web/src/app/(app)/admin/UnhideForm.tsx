'use client';

import { useActionState } from 'react';
import { type AdminActionState, unhideFromCompanions } from '@/lib/admin/actions';
import styles from './admin.module.css';

/** Bỏ ẩn người bị báo khỏi gợi ý bạn đồng hành (mục 5.10). */
export function UnhideForm({ userId }: { userId: string }) {
  const [state, dispatch, pending] = useActionState<AdminActionState, FormData>(
    unhideFromCompanions,
    {},
  );

  return (
    <form action={dispatch} className={styles.actions}>
      <input type="hidden" name="userId" value={userId} />
      <button type="submit" className={styles.button} disabled={pending}>
        {pending ? 'Đang bỏ ẩn…' : 'Bỏ ẩn khỏi gợi ý'}
      </button>
      {state.error && (
        <p role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
    </form>
  );
}
