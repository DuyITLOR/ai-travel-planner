'use client';

import type { DirectMessage } from '@atp/shared';
import Link from 'next/link';
import { startTransition, useActionState, useEffect, useId, useRef } from 'react';
import { UserPlusIcon } from '@/components/icons/UserPlusIcon';
import { TRIPS_PATH } from '@/lib/auth/routes';
import { lora } from '@/lib/fonts';
import { type SendState, inviteToTrip } from '@/lib/messages/actions';
import styles from '../messages.module.css';

/** Một nhóm của người gọi, đã tính trên server; `blocked` là lý do chưa mời được, hoặc `null`. */
export type TripOption = { id: string; name: string; memberCount: number; blocked: string | null };

/**
 * Nút "Mời vào nhóm" và hộp chọn nhóm (docs/contract/messages.md 4.4). Chỉ gửi id nhóm: tên và link
 * mời do api đọc từ nhóm. Gửi xong thì đóng và đưa tin mời cho `onSent` để khung chat hiện ngay.
 */
export function InviteDialog({
  userId,
  peerName,
  trips,
  onSent,
}: {
  userId: string;
  peerName: string;
  /** `null` khi không đọc được danh sách nhóm. */
  trips: TripOption[] | null;
  onSent: (message: DirectMessage) => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  // `null` clears the state, so an error from an earlier submit is gone when the dialog reopens.
  const [state, action, pending] = useActionState<SendState, FormData | null>(
    async (prev, form) => (form ? inviteToTrip(prev, form) : {}),
    {},
  );

  useEffect(() => {
    if (state.message) {
      onSent(state.message);
      ref.current?.close();
    }
  }, [state.message, state.at, onSent]);

  function open() {
    startTransition(() => action(null));
    ref.current?.showModal();
  }

  const available = trips?.filter((t) => t.blocked === null) ?? [];

  return (
    <>
      <button type="button" className={styles.inviteButton} onClick={open}>
        <UserPlusIcon size={20} />
        <span className={styles.inviteButtonText}>Mời vào nhóm</span>
      </button>
      <dialog ref={ref} className={styles.dialog} aria-labelledby={titleId}>
        <form action={action} className={styles.dialogForm}>
          <input type="hidden" name="userId" value={userId} />
          <div className={styles.dialogHead}>
            <h2 id={titleId} className={`${styles.dialogTitle} ${lora.className}`}>
              Mời {peerName} vào nhóm
            </h2>
            <button
              type="button"
              className={styles.close}
              aria-label="Đóng"
              onClick={() => ref.current?.close()}
            >
              ×
            </button>
          </div>

          {trips === null ? (
            <p className={styles.dialogText} role="alert">
              Chưa tải được danh sách nhóm. Tải lại trang rồi thử lại.
            </p>
          ) : trips.length === 0 ? (
            <p className={styles.dialogText}>
              Bạn chưa ở nhóm nào.{' '}
              <Link href={TRIPS_PATH} className={styles.inlineLink}>
                Tạo nhóm
              </Link>{' '}
              rồi quay lại mời.
            </p>
          ) : (
            <fieldset
              className={styles.tripGroup}
              aria-describedby={state.error ? errorId : undefined}
            >
              <legend className={styles.legend}>Chọn nhóm</legend>
              {trips.map((t) => (
                <label key={t.id} className={styles.tripOption} data-disabled={t.blocked !== null}>
                  <input
                    type="radio"
                    name="tripId"
                    value={t.id}
                    required
                    disabled={t.blocked !== null}
                    defaultChecked={available.length === 1 && t.blocked === null}
                  />
                  <span className={styles.tripOptionText}>
                    <span className={styles.tripOptionName}>{t.name}</span>
                    <span className={styles.tripOptionMeta}>
                      {t.blocked ?? `${t.memberCount} thành viên`}
                    </span>
                  </span>
                </label>
              ))}
            </fieldset>
          )}

          <p className={styles.dialogHint}>
            {peerName} nhận một thẻ mời trong cuộc trò chuyện và vào nhóm bằng link mời của nhóm.
          </p>

          {state.error && (
            <p id={errorId} role="alert" className={styles.error}>
              {state.error}
            </p>
          )}

          <div className={styles.dialogActions}>
            <button
              type="button"
              className={styles.outlineButton}
              onClick={() => ref.current?.close()}
            >
              Huỷ
            </button>
            <button
              type="submit"
              className={styles.pillButton}
              disabled={pending || available.length === 0}
            >
              {pending ? 'Đang gửi…' : 'Gửi lời mời'}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
