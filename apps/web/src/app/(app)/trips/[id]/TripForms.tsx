'use client';

import { TRIP_NAME_MAX } from '@atp/shared';
import { useActionState, useState } from 'react';
import { CopyIcon } from '@/components/icons/CopyIcon';
import { LinkIcon } from '@/components/icons/LinkIcon';
import { useFormStatus } from 'react-dom';
import type { TripFormState } from '../actions';
import { MoneyInput } from '../MoneyInput';
import styles from '../trips.module.css';

type Action = (prev: TripFormState, form: FormData) => Promise<TripFormState>;

function Submit({ label, busy, secondary }: { label: string; busy: string; secondary?: boolean }) {
  const { pending } = useFormStatus();
  return (
    <button
      type="submit"
      className={`${secondary ? styles.secondary : styles.submit} ${styles.block}`}
      disabled={pending}
    >
      {pending ? busy : label}
    </button>
  );
}

function Status({ state }: { state: TripFormState }) {
  if (state.error) {
    return (
      <p role="alert" className={styles.alert}>
        {state.error}
      </p>
    );
  }
  return (
    <p role="status" className={styles.notice}>
      {state.notice ?? ''}
    </p>
  );
}

/** Mức chi tối đa của chính người đang xem (contract 4.5). Để trống là bỏ cap. */
export function CapForm({ action, capVnd }: { action: Action; capVnd: number | null }) {
  const [state, formAction] = useActionState<TripFormState, FormData>(action, {});
  const error = state.fieldErrors?.capVnd;
  return (
    <form action={formAction} className={`${styles.form} ${styles.formStack}`} noValidate>
      <div className={styles.field}>
        <label htmlFor="my-cap" className={styles.label}>
          Mức chi tối đa của bạn (đồng)
        </label>
        <MoneyInput
          id="my-cap"
          name="capVnd"
          placeholder="Để trống: không giới hạn riêng"
          defaultValue={state.values?.capVnd ?? (capVnd === null ? '' : String(capVnd))}
          invalid={Boolean(error)}
          describedBy={error ? 'my-cap-error' : 'my-cap-hint'}
        />
        {error ? (
          <p id="my-cap-error" className={styles.fieldError}>
            {error}
          </p>
        ) : (
          <p id="my-cap-hint" className={styles.hint}>
            Chỉ bạn đặt được mức này. Cả nhóm thấy mức của nhau.
          </p>
        )}
      </div>
      <div className={styles.formFooter}>
        <Submit label="Lưu mức chi" busy="Đang lưu…" />
        <Status state={state} />
      </div>
    </form>
  );
}

/** Tên và tổng ngân sách; chỉ hiện cho người tạo (contract 4.4). */
export function TripSettingsForm({
  action,
  name,
  budgetVnd,
}: {
  action: Action;
  name: string;
  budgetVnd: number;
}) {
  const [state, formAction] = useActionState<TripFormState, FormData>(action, {});
  const fe = state.fieldErrors ?? {};
  return (
    <form action={formAction} className={`${styles.form} ${styles.formStack}`} noValidate>
      <div className={styles.field}>
        <label htmlFor="edit-name" className={styles.label}>
          Tên nhóm
        </label>
        <input
          id="edit-name"
          name="name"
          className={styles.input}
          maxLength={TRIP_NAME_MAX + 20}
          defaultValue={state.values?.name ?? name}
          aria-invalid={fe.name ? true : undefined}
          aria-describedby={fe.name ? 'edit-name-error' : undefined}
        />
        {fe.name ? (
          <p id="edit-name-error" className={styles.fieldError}>
            {fe.name}
          </p>
        ) : null}
      </div>
      <div className={styles.field}>
        <label htmlFor="edit-budget" className={styles.label}>
          Tổng ngân sách cả nhóm (đồng)
        </label>
        <MoneyInput
          id="edit-budget"
          name="budgetVnd"
          defaultValue={state.values?.budgetVnd ?? String(budgetVnd)}
          invalid={Boolean(fe.budgetVnd)}
          describedBy={fe.budgetVnd ? 'edit-budget-error' : undefined}
        />
        {fe.budgetVnd ? (
          <p id="edit-budget-error" className={styles.fieldError}>
            {fe.budgetVnd}
          </p>
        ) : null}
      </div>
      <div className={styles.formFooter}>
        <Submit label="Lưu thay đổi" busy="Đang lưu…" />
        <Status state={state} />
      </div>
    </form>
  );
}

/** Link mời: ai trong nhóm cũng chép được; người tạo làm được link mới (contract 4.6). */
export function InviteBox({
  link,
  expiresLabel,
  newInvite,
}: {
  link: string | null;
  expiresLabel: string | null;
  /** Chỉ có khi người xem là người tạo. */
  newInvite: Action | null;
}) {
  const [copied, setCopied] = useState(false);
  const [state, formAction] = useActionState<TripFormState, FormData>(
    newInvite ?? (async () => ({})),
    {},
  );

  async function copy() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }

  return (
    <div className={styles.inviteBox}>
      {link ? (
        <>
          <label htmlFor="invite-link" className={styles.label}>
            Link mời
          </label>
          <div className={styles.inviteRow}>
            <span className={styles.inviteField}>
              <LinkIcon size={16} className={styles.inviteIcon} />
              <input id="invite-link" className={styles.input} value={link} readOnly />
            </span>
            <button
              type="button"
              className={`${styles.secondary} ${styles.copy}`}
              onClick={copy}
              aria-describedby="invite-copied"
            >
              <CopyIcon size={18} />
              {copied ? 'Đã chép' : 'Chép'}
            </button>
          </div>
          <p id="invite-copied" role="status" className={styles.srOnly}>
            {copied ? 'Đã chép link mời.' : ''}
          </p>
          <p className={styles.hint}>Dùng được tới {expiresLabel}. Nhóm tối đa 8 người.</p>
        </>
      ) : (
        <p className={styles.nudge}>
          Link mời đã hết hạn.{' '}
          {newInvite ? 'Tạo link mới để mời thêm người.' : 'Nhờ người tạo nhóm làm link mới.'}
        </p>
      )}
      {newInvite ? (
        <form action={formAction} className={styles.formFooter}>
          <Submit label="Tạo link mới" busy="Đang tạo…" secondary />
          <Status state={state} />
        </form>
      ) : null}
    </div>
  );
}
