'use client';

import { type ReactNode, useActionState, useEffect, useId, useRef } from 'react';
import { useFormStatus } from 'react-dom';
import type { TripFormState } from '../actions';
import styles from '../trips.module.css';

type Action = (prev: TripFormState, form: FormData) => Promise<TripFormState>;

function Confirm({ label, busy, danger }: { label: string; busy: string; danger: boolean }) {
  const { pending } = useFormStatus();
  return (
    <button type="submit" className={danger ? styles.danger : styles.submit} disabled={pending}>
      {pending ? busy : label}
    </button>
  );
}

/**
 * Một nút mở hộp xác nhận (`<dialog>` thật: Esc đóng, focus giữ trong hộp). Chỉ khi bấm nút
 * trong hộp thì action mới chạy; lỗi hiện ngay trong hộp, thành công thì hộp tự đóng.
 */
export function ConfirmButton({
  action,
  trigger,
  triggerLabel,
  variant = 'ghost',
  title,
  children,
  confirmLabel,
  busyLabel,
  danger = true,
}: {
  action: Action;
  /** Nội dung của nút mở (chữ, có thể kèm icon). */
  trigger: ReactNode;
  /** Tên đầy đủ cho trình đọc màn hình khi chữ trên nút ngắn, vd. "Mời An ra khỏi nhóm". */
  triggerLabel?: string;
  variant?: 'ghost' | 'dangerOutline';
  title: string;
  children: ReactNode;
  confirmLabel: string;
  busyLabel: string;
  danger?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [state, formAction] = useActionState<TripFormState, FormData>(action, {});

  useEffect(() => {
    if (state.notice) dialog.current?.close();
  }, [state]);

  return (
    <>
      <button
        type="button"
        className={variant === 'ghost' ? styles.ghost : styles.dangerOutline}
        aria-label={triggerLabel}
        aria-haspopup="dialog"
        onClick={() => dialog.current?.showModal()}
      >
        {trigger}
      </button>
      <dialog ref={dialog} className={styles.dialog} aria-labelledby={titleId}>
        <form action={formAction} className={styles.dialogBody}>
          <h2 id={titleId} className={styles.cardTitle}>
            {title}
          </h2>
          <div className={styles.dialogText}>{children}</div>
          {state.error ? (
            <p role="alert" className={styles.alert}>
              {state.error}
            </p>
          ) : null}
          <div className={styles.dialogActions}>
            <button
              type="button"
              className={styles.secondary}
              onClick={() => dialog.current?.close()}
            >
              Huỷ
            </button>
            <Confirm label={confirmLabel} busy={busyLabel} danger={danger} />
          </div>
        </form>
      </dialog>
    </>
  );
}
