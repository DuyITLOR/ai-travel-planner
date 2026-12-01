'use client';

import { POST_BODY_MAX } from '@atp/shared';
import { useActionState, useEffect, useRef, useState, useTransition } from 'react';
import { checkPostImage, newImagePath, POST_IMAGE_BUCKET } from '@/lib/posts/image';
import { supabaseBrowser } from '@/lib/supabase/client';
import appStyles from '../app.module.css';
import { createPost, type ActionState } from './actions';
import styles from './community.module.css';
import { PlacePicker, type PlaceOption } from './PlacePicker';
import { SubmitText } from './PostControls';

export function Composer({
  places,
  canPromote,
  avatar,
  userId,
}: {
  places: PlaceOption[];
  canPromote: boolean;
  /** Chữ cái đầu của người đang đăng. */
  avatar: string;
  /** Thư mục ảnh của người dùng trong bucket ("<user id>/"). */
  userId: string;
}) {
  const [state, dispatch, isPending] = useActionState<ActionState, FormData>(createPost, {});
  const [uploading, startUpload] = useTransition();
  const fileRef = useRef<HTMLInputElement>(null);
  const bodyRef = useRef<HTMLTextAreaElement>(null);

  // Mọi ô đều có kiểm soát: khi đăng lỗi, người dùng giữ nguyên chữ, ảnh, địa điểm, loại bài.
  const [text, setText] = useState('');
  const [kind, setKind] = useState<'moment' | 'promo'>('moment');
  const [place, setPlace] = useState<PlaceOption | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const busy = isPending || uploading;

  // Đăng xong mới xoá form.
  useEffect(() => {
    if (!state.ok) return;
    setText('');
    setKind('moment');
    setPlace(null);
    setFile(null);
    setPreview(null);
    if (fileRef.current) fileRef.current.value = '';
    if (bodyRef.current) bodyRef.current.style.height = '';
  }, [state.ok, state.at]);

  useEffect(() => () => (preview ? URL.revokeObjectURL(preview) : undefined), [preview]);

  function onFile(e: React.ChangeEvent<HTMLInputElement>) {
    const picked = e.target.files?.[0] ?? null;
    setLocalError(null);
    if (!picked) return;
    const check = checkPostImage(picked);
    if (!check.ok) {
      setLocalError(check.error);
      e.target.value = '';
      return;
    }
    setFile(picked);
    setPreview(URL.createObjectURL(picked));
  }

  function clearImage() {
    if (fileRef.current) fileRef.current.value = '';
    setFile(null);
    setPreview(null);
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    // Không dùng prop `action`: React 19 tự xoá form sau action kể cả khi action báo lỗi.
    e.preventDefault();
    if (busy || text.trim() === '') return;
    setLocalError(null);

    startUpload(async () => {
      // Ảnh đi thẳng từ trình duyệt lên Storage (RLS chỉ cho ghi vào thư mục của mình),
      // nên server action chỉ nhận đường dẫn: không vướng giới hạn body 4,5 MB của Vercel.
      let imagePath = '';
      if (file) {
        const check = checkPostImage(file);
        if (!check.ok) {
          setLocalError(check.error);
          return;
        }
        imagePath = newImagePath(userId, check.ext);
        const { error } = await supabaseBrowser()
          .storage.from(POST_IMAGE_BUCKET)
          .upload(imagePath, file, { contentType: file.type, upsert: false });
        if (error) {
          setLocalError('Không tải được ảnh lên. Thử lại sau.');
          return;
        }
      }

      const form = new FormData();
      form.set('body', text);
      form.set('kind', canPromote ? kind : 'moment');
      form.set('placeId', place?.id ?? '');
      form.set('imagePath', imagePath);
      dispatch(form);
    });
  }

  const error = localError ?? (busy ? null : state.error);
  const showMeta = Boolean(place) || canPromote || text.length > POST_BODY_MAX - 200;

  return (
    <form onSubmit={onSubmit} className={styles.composer} aria-busy={busy}>
      {/* Một hàng: avatar | ô nhập | ảnh | địa điểm | Đăng. */}
      <div className={styles.composerTop}>
        <span aria-hidden="true" className={styles.avatar}>
          {avatar}
        </span>
        <label htmlFor="post-body" className={appStyles.sr}>
          Nội dung bài đăng
        </label>
        <textarea
          ref={bodyRef}
          id="post-body"
          required
          rows={1}
          maxLength={POST_BODY_MAX}
          placeholder="Chia sẻ một khoảnh khắc…"
          className={styles.textarea}
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            // Tự cao theo nội dung: bắt đầu một dòng, không chừa khoảng trống.
            e.target.style.height = 'auto';
            e.target.style.height = `${e.target.scrollHeight}px`;
          }}
        />
        <label className={styles.fileLabel} title="Thêm ảnh">
          <svg
            aria-hidden="true"
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <rect x="3" y="4" width="18" height="16" rx="3" />
            <path d="m3 16 5-5 4 4 3-3 6 6" />
            <circle cx="9" cy="9" r="1.5" />
          </svg>
          <span className={appStyles.sr}>Thêm ảnh</span>
          <input
            ref={fileRef}
            type="file"
            accept="image/jpeg,image/png,image/webp"
            onChange={onFile}
          />
        </label>
        <PlacePicker places={places} selected={place} onChange={setPlace} />
        <SubmitText
          label="Đăng"
          pendingLabel={uploading && file ? 'Đang tải ảnh…' : 'Đang đăng…'}
          pending={busy}
          disabled={text.trim() === ''}
        />
      </div>

      {preview && (
        <div className={styles.preview}>
          <img src={preview} alt="Ảnh sẽ đăng" />
          <button type="button" className={styles.textButton} onClick={clearImage} disabled={busy}>
            Bỏ ảnh
          </button>
        </div>
      )}

      {showMeta && (
        <div className={styles.composerMeta}>
          {place && (
            <span className={styles.chip}>
              <svg
                aria-hidden="true"
                width="14"
                height="14"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
              >
                <path d="M12 21s-7-6.2-7-11a7 7 0 0 1 14 0c0 4.8-7 11-7 11z" />
                <circle cx="12" cy="10" r="2.5" />
              </svg>
              <span className={styles.chipText}>{place.name}</span>
              <button
                type="button"
                className={styles.chipClear}
                aria-label={`Bỏ gắn ${place.name}`}
                onClick={() => setPlace(null)}
              >
                ×
              </button>
            </span>
          )}
          {canPromote && (
            <>
              <label htmlFor="post-kind" className={appStyles.sr}>
                Loại bài
              </label>
              <select
                id="post-kind"
                value={kind}
                onChange={(e) => setKind(e.target.value === 'promo' ? 'promo' : 'moment')}
                className={styles.select}
              >
                <option value="moment">Khoảnh khắc</option>
                <option value="promo">Quảng bá</option>
              </select>
            </>
          )}
          <span className={styles.spacer} />
          <span className={styles.counter} aria-live="polite">
            {text.length > POST_BODY_MAX - 200 ? `${text.length}/${POST_BODY_MAX}` : ''}
          </span>
        </div>
      )}

      {error && (
        <p role="alert" className={`${styles.error} ${styles.composerError}`}>
          {error}
        </p>
      )}
    </form>
  );
}
