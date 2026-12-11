'use client';

import Link from 'next/link';
import { useOptimistic, useState, useTransition } from 'react';
import { BookmarkIcon } from '@/components/icons/BookmarkIcon';
import { EXPLORE_PATH, SIGN_IN_PATH } from '@/lib/auth/routes';
import { type ActionState, toggleSaved } from '@/lib/notebook/actions';
import styles from './notebookActions.module.css';

/**
 * Nút bookmark ở góc thẻ địa điểm trên trang Khám phá: lưu hoặc bỏ lưu vào "Muốn đi" mà không
 * rời trang. Nằm cạnh link của thẻ (không lồng trong `<a>`). Khách bấm thì sang đăng nhập.
 */
export function SaveCardButton({
  placeId,
  placeName,
  signedIn,
  saved,
}: {
  placeId: string;
  placeName: string;
  signedIn: boolean;
  saved: boolean;
}) {
  const [optimisticSaved, setOptimisticSaved] = useOptimistic(saved);
  const [, startTransition] = useTransition();
  const [result, setResult] = useState<ActionState>({});

  if (!signedIn) {
    return (
      <Link
        href={`${SIGN_IN_PATH}?next=${encodeURIComponent(EXPLORE_PATH)}`}
        className={styles.cardSave}
        aria-label={`Đăng nhập để lưu ${placeName}`}
      >
        <BookmarkIcon size={22} />
      </Link>
    );
  }

  function onSave() {
    const form = new FormData();
    form.set('placeId', placeId);
    form.set('saved', optimisticSaved ? '1' : '0');
    setResult({});
    startTransition(async () => {
      setOptimisticSaved(!optimisticSaved);
      setResult(await toggleSaved(form));
    });
  }

  return (
    <>
      <button
        type="button"
        className={`${styles.cardSave} ${optimisticSaved ? styles.cardSaveOn : ''}`}
        onClick={onSave}
        aria-pressed={optimisticSaved}
        aria-label={optimisticSaved ? `Bỏ lưu ${placeName}` : `Lưu ${placeName}`}
        title={optimisticSaved ? 'Bỏ lưu' : 'Lưu vào Muốn đi'}
      >
        <BookmarkIcon size={22} filled={optimisticSaved} />
      </button>
      {result.error && (
        <p role="alert" className={styles.cardSaveError}>
          {result.error}
        </p>
      )}
    </>
  );
}
