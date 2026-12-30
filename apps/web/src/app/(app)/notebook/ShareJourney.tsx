'use client';

import { JOURNEY_MIN, POST_BODY_MAX } from '@atp/shared';
import Link from 'next/link';
import { startTransition, useActionState, useId, useRef, useState } from 'react';
import { UsersIcon } from '@/components/icons/UsersIcon';
import type { JourneyStop } from '@/components/JourneyReplay';
import dialogStyles from '@/components/notebookActions.module.css';
import { lora } from '@/lib/fonts';
import { type ActionState, shareJourney } from '../community/actions';
import styles from './shareJourney.module.css';

/**
 * Nút và hộp thoại đăng hành trình lên Cộng đồng. Mọi nơi được chọn sẵn; bài công khai nên người
 * dùng bỏ chọn được từng nơi, và ngày check-in không được gửi đi.
 */
export function ShareJourney({ stops }: { stops: JourneyStop[] }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  const [excluded, setExcluded] = useState<ReadonlySet<string>>(new Set());
  const [body, setBody] = useState('');
  // `null` xoá trạng thái cũ, để lần mở sau không còn lỗi hay lời báo của lần trước.
  const [state, action, pending] = useActionState<ActionState, FormData | null>(
    (prev, form) => (form ? shareJourney(prev, form) : {}),
    {},
  );
  const chosen = stops.filter((s) => !excluded.has(s.id));

  function open() {
    setExcluded(new Set());
    setBody('Hành trình khám phá TP.HCM của mình.');
    startTransition(() => action(null));
    ref.current?.showModal();
  }

  function toggle(id: string) {
    const next = new Set(excluded);
    if (!next.delete(id)) next.add(id);
    setExcluded(next);
  }

  const close = () => ref.current?.close();

  return (
    <>
      <button type="button" className={dialogStyles.outlineButton} onClick={open}>
        <UsersIcon size={18} />
        Chia sẻ
      </button>
      <dialog ref={ref} className={dialogStyles.dialog} aria-labelledby={titleId}>
        <form action={action} className={dialogStyles.dialogForm}>
          <div className={dialogStyles.dialogHead}>
            <h2 id={titleId} className={`${dialogStyles.dialogTitle} ${lora.className}`}>
              {state.ok ? 'Đã đăng lên Cộng đồng' : 'Chia sẻ hành trình lên Cộng đồng'}
            </h2>
            <button type="button" className={dialogStyles.close} aria-label="Đóng" onClick={close}>
              ×
            </button>
          </div>

          {state.ok ? (
            <>
              <p className={dialogStyles.hint} role="status">
                Mọi người có thể xem và phát lại hành trình của bạn trên bản đồ.
              </p>
              <div className={dialogStyles.dialogActions}>
                <button type="button" className={dialogStyles.outlineButton} onClick={close}>
                  Đóng
                </button>
                <Link href="/community" className={dialogStyles.pillButton}>
                  Xem bài đăng
                </Link>
              </div>
            </>
          ) : (
            <>
              <label className={dialogStyles.field}>
                <span className={dialogStyles.sr}>Nội dung bài đăng</span>
                <textarea
                  name="body"
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  maxLength={POST_BODY_MAX}
                  required
                  placeholder="Kể đôi điều về hành trình của bạn…"
                  className={dialogStyles.textarea}
                  aria-describedby={state.error ? errorId : undefined}
                />
                <span className={dialogStyles.counter} aria-hidden="true">
                  {body.length}/{POST_BODY_MAX}
                </span>
              </label>

              <fieldset className={styles.stops}>
                <legend className={styles.legend}>
                  Các nơi trong hành trình ({chosen.length}/{stops.length})
                </legend>
                <div className={styles.list}>
                  {stops.map((s) => (
                    <label key={s.id} className={styles.stop}>
                      <input
                        type="checkbox"
                        name="journeyPlaceIds"
                        value={s.id}
                        checked={!excluded.has(s.id)}
                        onChange={() => toggle(s.id)}
                      />
                      <span>
                        {s.name}
                        <small>{s.district}</small>
                      </span>
                    </label>
                  ))}
                </div>
              </fieldset>

              <p className={dialogStyles.hint}>
                Bài đăng công khai. Ngày check-in và ghi chú của bạn không được chia sẻ.
              </p>

              {state.error && (
                <p id={errorId} role="alert" className={dialogStyles.error}>
                  {state.error}
                </p>
              )}

              <div className={dialogStyles.dialogActions}>
                <button type="button" className={dialogStyles.outlineButton} onClick={close}>
                  Huỷ
                </button>
                <button
                  type="submit"
                  className={dialogStyles.pillButton}
                  disabled={pending || chosen.length < JOURNEY_MIN || body.trim() === ''}
                >
                  {pending ? 'Đang đăng…' : 'Đăng bài'}
                </button>
              </div>
            </>
          )}
        </form>
      </dialog>
    </>
  );
}
