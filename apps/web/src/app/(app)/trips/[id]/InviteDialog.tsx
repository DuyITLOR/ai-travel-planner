'use client';

import { useActionState, useEffect, useRef, useState } from 'react';
import { useFormStatus } from 'react-dom';
import { CheckIcon } from '@/components/icons/CheckIcon';
import { CopyIcon } from '@/components/icons/CopyIcon';
import { LinkIcon } from '@/components/icons/LinkIcon';
import type { TripFormState } from '../actions';
import styles from '../trips.module.css';

type Action = (prev: TripFormState, form: FormData) => Promise<TripFormState>;

/** Id của hộp mời; `InviteTrigger` mở hộp theo id này. */
export const INVITE_DIALOG_ID = 'invite-dialog';

function Renew() {
  const { pending } = useFormStatus();
  return (
    <button type="submit" className={styles.ghost} disabled={pending}>
      {pending ? 'Đang tạo…' : 'Tạo link mới'}
    </button>
  );
}

/**
 * Hộp mời bạn bè (contract 4.6): link mời, nút chép, hạn dùng và số chỗ còn lại. Ai trong nhóm cũng chép được; chỉ người tạo làm được link mới.
 */
export function InviteDialog({
  link,
  expiresLabel,
  seatsLeft,
  newInvite,
}: {
  link: string | null;
  expiresLabel: string | null;
  seatsLeft: number;
  /** Chỉ có khi người xem là người tạo. */
  newInvite: Action | null;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [copied, setCopied] = useState(false);
  const [state, formAction] = useActionState<TripFormState, FormData>(
    newInvite ?? (async () => ({})),
    {},
  );

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(t);
  }, [copied]);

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
    <dialog
      ref={dialog}
      id={INVITE_DIALOG_ID}
      className={`${styles.dialog} ${styles.inviteDialog}`}
      aria-labelledby="invite-title"
    >
      <div className={styles.dialogBody}>
        <h2 id="invite-title" className={styles.cardTitle}>
          Mời bạn bè
        </h2>

        {seatsLeft <= 0 ? (
          <p className={styles.nudge}>Nhóm đã đủ 8 người, không mời thêm được.</p>
        ) : link ? (
          <>
            <div className={styles.linkBox}>
              <label htmlFor="invite-link" className={styles.srOnly}>
                Link mời
              </label>
              <LinkIcon size={16} className={styles.linkBoxIcon} />
              <input id="invite-link" className={styles.linkBoxInput} value={link} readOnly />
              <button
                type="button"
                className={`${styles.submit} ${styles.linkBoxCopy}`}
                // Mở hộp thì focus ở nút chép, không bôi đen cả link trong ô.
                autoFocus
                onClick={copy}
              >
                {copied ? <CheckIcon size={18} /> : <CopyIcon size={18} />}
                {copied ? 'Đã chép' : 'Chép link'}
              </button>
            </div>
            <p role="status" className={styles.srOnly}>
              {copied ? 'Đã chép link mời.' : ''}
            </p>
            <p className={styles.inviteMeta}>
              <span>Dùng được tới {expiresLabel}</span>
              <span aria-hidden="true">·</span>
              <span>Còn {seatsLeft} chỗ</span>
            </p>
          </>
        ) : (
          <p className={styles.nudge}>
            Link mời đã hết hạn.{' '}
            {newInvite
              ? 'Tạo link mới bên dưới để mời thêm người.'
              : 'Nhờ người tạo nhóm làm link mới.'}
          </p>
        )}

        {newInvite ? (
          <form action={formAction} className={styles.renewRow}>
            <span className={styles.hint}>Link mới thay link cũ, link cũ không vào được nữa.</span>
            <Renew />
          </form>
        ) : null}
        {state.error ? (
          <p role="alert" className={styles.alert}>
            {state.error}
          </p>
        ) : state.notice ? (
          <p role="status" className={styles.notice}>
            {state.notice}
          </p>
        ) : null}

        <div className={styles.dialogActions}>
          <button
            type="button"
            className={styles.secondary}
            onClick={() => dialog.current?.close()}
          >
            Xong
          </button>
        </div>
      </div>
    </dialog>
  );
}
