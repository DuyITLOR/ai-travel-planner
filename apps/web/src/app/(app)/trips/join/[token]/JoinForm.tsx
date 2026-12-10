'use client';

import { useActionState } from 'react';
import { useFormStatus } from 'react-dom';
import type { TripFormState } from '../../actions';
import styles from '../../trips.module.css';

function Submit() {
  const { pending } = useFormStatus();
  return (
    <button type="submit" className={styles.submit} disabled={pending}>
      {pending ? 'Đang vào nhóm…' : 'Vào nhóm'}
    </button>
  );
}

export function JoinForm({
  action,
}: {
  action: (prev: TripFormState, form: FormData) => Promise<TripFormState>;
}) {
  const [state, formAction] = useActionState<TripFormState, FormData>(action, {});
  return (
    <form action={formAction} className={styles.form}>
      {state.error ? (
        <p role="alert" className={styles.alert}>
          {state.error}
        </p>
      ) : null}
      <div className={styles.formFooter}>
        <Submit />
      </div>
    </form>
  );
}
