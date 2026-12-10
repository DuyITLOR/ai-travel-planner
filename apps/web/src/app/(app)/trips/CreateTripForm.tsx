'use client';

import { TRIP_NAME_MAX } from '@atp/shared';
import { useActionState } from 'react';
import { useFormStatus } from 'react-dom';
import { type TripFormState, createTripAction } from './actions';
import styles from './trips.module.css';

function Submit() {
  const { pending } = useFormStatus();
  return (
    <button type="submit" className={styles.submit} disabled={pending}>
      {pending ? 'Đang tạo…' : 'Tạo nhóm'}
    </button>
  );
}

export function CreateTripForm() {
  const [state, action] = useActionState<TripFormState, FormData>(createTripAction, {});
  const fe = state.fieldErrors ?? {};
  return (
    <form action={action} className={styles.form} noValidate>
      {state.error ? (
        <p role="alert" className={styles.alert}>
          {state.error}
        </p>
      ) : null}
      <div className={styles.field}>
        <label htmlFor="trip-name" className={styles.label}>
          Tên nhóm
        </label>
        <input
          id="trip-name"
          name="name"
          className={styles.input}
          maxLength={TRIP_NAME_MAX + 20}
          placeholder="Cuối tuần Sài Gòn"
          defaultValue={state.values?.name ?? ''}
          aria-invalid={fe.name ? true : undefined}
          aria-describedby={fe.name ? 'trip-name-error' : undefined}
          required
        />
        {fe.name ? (
          <p id="trip-name-error" className={styles.fieldError}>
            {fe.name}
          </p>
        ) : null}
      </div>
      <div className={styles.field}>
        <label htmlFor="trip-budget" className={styles.label}>
          Tổng ngân sách cả nhóm (đồng)
        </label>
        <input
          id="trip-budget"
          name="budgetVnd"
          className={styles.input}
          inputMode="numeric"
          placeholder="4000000"
          defaultValue={state.values?.budgetVnd ?? ''}
          aria-invalid={fe.budgetVnd ? true : undefined}
          aria-describedby={fe.budgetVnd ? 'trip-budget-error' : undefined}
          required
        />
        {fe.budgetVnd ? (
          <p id="trip-budget-error" className={styles.fieldError}>
            {fe.budgetVnd}
          </p>
        ) : null}
      </div>
      <div className={styles.formFooter}>
        <Submit />
      </div>
    </form>
  );
}
