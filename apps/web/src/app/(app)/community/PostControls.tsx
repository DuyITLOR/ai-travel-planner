'use client';

import { COMMENT_BODY_MAX } from '@atp/shared';
import { useActionState, useEffect, useOptimistic, useState, useTransition } from 'react';
import { useFormStatus } from 'react-dom';
import appStyles from '../app.module.css';
import { addComment, toggleLike, type ActionState } from './actions';
import styles from './community.module.css';

const HEART =
  'M12 20s-7.5-4.6-7.5-10A4.5 4.5 0 0 1 12 7.5 4.5 4.5 0 0 1 19.5 10c0 5.4-7.5 10-7.5 10z';

/** Hàng icon (thích, bình luận) và dòng "N lượt thích"; bấm thích đổi ngay rồi mới gửi. */
export function PostActions({
  postId,
  liked,
  count,
  signedIn,
  idPrefix = 'comment',
}: {
  postId: string;
  liked: boolean;
  count: number;
  signedIn: boolean;
  /** Cùng giá trị với `CommentForm` đi kèm; khung xem chi tiết dùng tiền tố riêng để id không trùng. */
  idPrefix?: string;
}) {
  const [state, setOptimistic] = useOptimistic({ liked, count });
  const [, startTransition] = useTransition();

  function onLike() {
    const form = new FormData();
    form.set('postId', postId);
    form.set('liked', state.liked ? '1' : '0');
    startTransition(async () => {
      setOptimistic({ liked: !state.liked, count: state.count + (state.liked ? -1 : 1) });
      await toggleLike(form);
    });
  }

  return (
    <>
      <div className={styles.actions}>
        <button
          type="button"
          onClick={onLike}
          disabled={!signedIn}
          aria-pressed={state.liked}
          aria-label={state.liked ? 'Bỏ thích' : 'Thích'}
          title={signedIn ? undefined : 'Đăng nhập để thích bài này'}
          className={`${styles.icon} ${state.liked ? styles.liked : ''}`}
        >
          <svg
            aria-hidden="true"
            width="24"
            height="24"
            viewBox="0 0 24 24"
            fill={state.liked ? 'currentColor' : 'none'}
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          >
            <path d={HEART} />
          </svg>
        </button>
        {signedIn && (
          <label htmlFor={`${idPrefix}-${postId}`} className={styles.icon} aria-label="Bình luận">
            <svg
              aria-hidden="true"
              width="24"
              height="24"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M20.5 11.5a8.5 8.5 0 0 1-12.6 7.4L3.5 20l1.2-4.2A8.5 8.5 0 1 1 20.5 11.5z" />
            </svg>
          </label>
        )}
      </div>
      {state.count > 0 && (
        <p className={styles.likes}>{state.count.toLocaleString('vi-VN')} lượt thích</p>
      )}
    </>
  );
}

export function CommentForm({
  postId,
  idPrefix = 'comment',
}: {
  postId: string;
  idPrefix?: string;
}) {
  const [state, dispatch, isPending] = useActionState<ActionState, FormData>(addComment, {});
  const [, startSend] = useTransition();
  // Có kiểm soát và gửi bằng onSubmit: React 19 tự xoá form sau `action` kể cả khi lỗi,
  // nên bình luận lỗi sẽ mất chữ. Chỉ xoá khi gửi thành công.
  const [text, setText] = useState('');
  useEffect(() => {
    if (state.ok) setText('');
  }, [state.ok, state.at]);

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (isPending || text.trim() === '') return;
    const form = new FormData();
    form.set('postId', postId);
    form.set('body', text);
    startSend(() => dispatch(form));
  }

  const inputId = `${idPrefix}-${postId}`;
  return (
    <>
      <form onSubmit={onSubmit} className={styles.commentForm}>
        <label htmlFor={inputId} className={appStyles.sr}>
          Thêm bình luận
        </label>
        <input
          id={inputId}
          required
          maxLength={COMMENT_BODY_MAX}
          placeholder="Thêm bình luận…"
          autoComplete="off"
          className={styles.bare}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        <SubmitText
          label="Đăng"
          pendingLabel="Đang gửi…"
          pending={isPending}
          disabled={text.trim() === ''}
        />
      </form>
      {state.error && !isPending && (
        <p role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
    </>
  );
}

/** Nút chữ "Đăng"/"Lưu". `pending` truyền vào khi form gửi bằng onSubmit thay vì `action`. */
export function SubmitText({
  label,
  pendingLabel,
  disabled,
  pending,
}: {
  label: string;
  pendingLabel: string;
  disabled?: boolean;
  pending?: boolean;
}) {
  const status = useFormStatus();
  const busy = pending ?? status.pending;
  return (
    <button type="submit" className={styles.postButton} disabled={disabled || busy}>
      {busy ? pendingLabel : label}
    </button>
  );
}
