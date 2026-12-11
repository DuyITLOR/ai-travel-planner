'use client';

import { VISIT_NOTE_MAX } from '@atp/shared';
import Link from 'next/link';
import {
  useActionState,
  useEffect,
  useId,
  useOptimistic,
  useRef,
  useState,
  useTransition,
} from 'react';
import { BookmarkIcon } from '@/components/icons/BookmarkIcon';
import { PinIcon } from '@/components/icons/PinIcon';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { lora } from '@/lib/fonts';
import appStyles from '../../app.module.css';
import { type ActionState, checkIn, toggleSaved } from '../../notebook/actions';
import styles from '../../notebook/notebook.module.css';
import { ReviewDialog } from '../../notebook/ReviewDialog';

function signInHref(placeId: string): string {
  return `${SIGN_IN_PATH}?next=${encodeURIComponent(`/places/${placeId}`)}`;
}

/**
 * Nút Lưu và "Check-in tại đây" kèm hộp thoại check-in (artboard so-dia-diem-3). Đã check-in thì
 * hiện ngày check-in và nút viết review. Khách bấm thì sang trang đăng nhập rồi quay lại đây.
 * `card`: dạng gọn trong thẻ "Muốn đi" của trang /notebook (nút Lưu chỉ còn icon).
 */
export function PlaceNotebookActions({
  placeId,
  placeName,
  signedIn,
  saved,
  visit,
  variant = 'page',
}: {
  placeId: string;
  placeName: string;
  signedIn: boolean;
  saved: boolean;
  visit: { visitedLabel: string; review: { rating: number; body: string | null } | null } | null;
  variant?: 'page' | 'card';
}) {
  const [optimisticSaved, setOptimisticSaved] = useOptimistic(saved);
  const [, startTransition] = useTransition();
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const errorId = useId();
  const [note, setNote] = useState('');
  const [saveResult, setSaveResult] = useState<ActionState>({});
  // `null` clears the state, so an error from an earlier submit is gone when the dialog reopens.
  const [state, action, pending] = useActionState<ActionState, FormData | null>(
    (prev, form) => (form ? checkIn(prev, form) : {}),
    {},
  );

  useEffect(() => {
    if (state.ok) ref.current?.close();
  }, [state.ok, state.at]);

  if (!signedIn) {
    const signIn = signInHref(placeId);
    return (
      <div className={styles.actions}>
        <Link href={signIn} className={styles.outlineButton}>
          <BookmarkIcon size={20} />
          Lưu
        </Link>
        <Link href={signIn} className={styles.pillButton}>
          <PinIcon size={20} />
          Check-in tại đây
        </Link>
      </div>
    );
  }

  function onSave() {
    const form = new FormData();
    form.set('placeId', placeId);
    form.set('saved', optimisticSaved ? '1' : '0');
    setSaveResult({});
    startTransition(async () => {
      setOptimisticSaved(!optimisticSaved);
      const result = await toggleSaved(form);
      setSaveResult(result);
    });
  }

  const saveAlert = saveResult.error ? (
    <p role="alert" className={styles.error}>
      {saveResult.error}{' '}
      {saveResult.signInRequired && <Link href={signInHref(placeId)}>Đăng nhập</Link>}
    </p>
  ) : null;

  const saveButton =
    variant === 'card' ? (
      <button
        type="button"
        className={styles.iconButton}
        onClick={onSave}
        aria-pressed={optimisticSaved}
        aria-label={optimisticSaved ? `Bỏ lưu ${placeName}` : `Lưu ${placeName}`}
      >
        <BookmarkIcon size={26} filled={optimisticSaved} />
      </button>
    ) : (
      <button
        type="button"
        className={styles.outlineButton}
        onClick={onSave}
        aria-pressed={optimisticSaved}
      >
        <BookmarkIcon size={20} filled={optimisticSaved} />
        {optimisticSaved ? 'Đã lưu' : 'Lưu'}
      </button>
    );

  if (visit) {
    return (
      <div className={styles.actions}>
        {saveButton}
        {saveAlert}
        <span className={styles.chip}>Đã check-in {visit.visitedLabel}</span>
        <ReviewDialog
          placeId={placeId}
          placeName={placeName}
          visitedLabel={visit.visitedLabel}
          review={visit.review}
        />
      </div>
    );
  }

  return (
    <div className={styles.actions}>
      {saveButton}
      {saveAlert}
      <button
        type="button"
        className={styles.pillButton}
        aria-label={variant === 'card' ? `Check-in ${placeName}` : undefined}
        onClick={() => {
          setNote('');
          startTransition(() => action(null));
          ref.current?.showModal();
        }}
      >
        {variant === 'page' && <PinIcon size={20} />}
        {variant === 'page' ? 'Check-in tại đây' : 'Check-in'}
      </button>

      <dialog ref={ref} className={styles.dialog} aria-labelledby={titleId}>
        <form action={action} className={styles.dialogForm}>
          <input type="hidden" name="placeId" value={placeId} />
          <div className={styles.dialogHead}>
            <span className={styles.dialogIcon} aria-hidden="true">
              <PinIcon size={30} />
            </span>
            <h2 id={titleId} className={`${styles.dialogTitle} ${lora.className}`}>
              Check-in tại {placeName}?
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

          <label className={styles.field}>
            <span className={appStyles.sr}>Ghi chú (tuỳ chọn)</span>
            <textarea
              name="note"
              value={note}
              onChange={(e) => setNote(e.target.value)}
              maxLength={VISIT_NOTE_MAX}
              placeholder="Đi với ai, cảm nhận nhanh… (tuỳ chọn)"
              className={styles.textarea}
              aria-describedby={state.error ? errorId : undefined}
            />
            <span className={styles.counter} aria-hidden="true">
              {note.length}/{VISIT_NOTE_MAX}
            </span>
          </label>

          <p className={styles.hint}>Check-in xong bạn có thể viết review.</p>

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
            <button type="submit" className={styles.pillButton} disabled={pending}>
              {pending ? 'Đang lưu…' : 'Check-in'}
            </button>
          </div>
        </form>
      </dialog>
    </div>
  );
}
