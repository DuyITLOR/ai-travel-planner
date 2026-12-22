'use client';

import { POST_BODY_MAX } from '@atp/shared';
import Link from 'next/link';
import { useActionState, useEffect, useLayoutEffect, useRef, useState, useTransition } from 'react';
import {
  checkPostImage,
  newImagePath,
  POST_IMAGE_BUCKET,
  POST_IMAGES_MAX,
} from '@/lib/posts/image';
import { insertEmoji } from '@/lib/posts/emoji';
import { FEED_FILTER_LABEL, feedHref } from '@/lib/posts/feed';
import { supabaseBrowser } from '@/lib/supabase/client';
import appStyles from '../app.module.css';
import { createPost, type ActionState } from './actions';
import styles from './community.module.css';
import { EmojiPicker } from './EmojiPicker';
import { PlacePicker, type PlaceOption } from './PlacePicker';
import { SubmitText } from './PostControls';

export function Composer({
  places,
  canPromote,
  avatar,
  avatarSrc,
  userId,
}: {
  places: PlaceOption[];
  canPromote: boolean;
  /** Chữ cái đầu của người đang đăng, hiện khi chưa có ảnh đại diện. */
  avatar: string;
  /** URL ảnh đại diện, `null` khi chưa có. */
  avatarSrc: string | null;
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
  const [images, setImages] = useState<{ file: File; preview: string }[]>([]);
  const [localError, setLocalError] = useState<string | null>(null);

  const busy = isPending || uploading;

  // Đăng xong mới xoá form.
  useEffect(() => {
    if (!state.ok) return;
    setText('');
    setKind('moment');
    setPlace(null);
    setImages([]);
    if (fileRef.current) fileRef.current.value = '';
    if (bodyRef.current) bodyRef.current.style.height = '';
  }, [state.ok, state.at]);

  // Giải phóng URL xem trước của ảnh đã bỏ (và của mọi ảnh khi rời trang).
  const previews = useRef<string[]>([]);
  useEffect(() => {
    const now = images.map((i) => i.preview);
    for (const url of previews.current) if (!now.includes(url)) URL.revokeObjectURL(url);
    previews.current = now;
  }, [images]);
  useEffect(() => () => previews.current.forEach((url) => URL.revokeObjectURL(url)), []);

  function onFiles(e: React.ChangeEvent<HTMLInputElement>) {
    const picked = Array.from(e.target.files ?? []);
    // Cho chọn lại cùng file sau khi bỏ.
    e.target.value = '';
    setLocalError(null);
    if (picked.length === 0) return;

    const room = POST_IMAGES_MAX - images.length;
    const ok: File[] = [];
    let error: string | null = null;
    for (const file of picked) {
      const check = checkPostImage(file);
      if (!check.ok) error = check.error;
      else ok.push(file);
    }
    if (ok.length > room) error = `Mỗi bài tối đa ${POST_IMAGES_MAX} ảnh.`;
    setLocalError(error);
    const added = ok.slice(0, Math.max(0, room));
    setImages((prev) => [
      ...prev,
      ...added.map((file) => ({ file, preview: URL.createObjectURL(file) })),
    ]);
  }

  // Con trỏ cần đặt lại sau khi chèn emoji (chữ đổi thì trình duyệt đưa con trỏ về cuối).
  const caretAfterRender = useRef<number | null>(null);
  useLayoutEffect(() => {
    const el = bodyRef.current;
    const at = caretAfterRender.current;
    caretAfterRender.current = null;
    if (!el || at === null) return;
    el.setSelectionRange(at, at);
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);

  /** Chèn emoji tại con trỏ (textarea giữ vị trí con trỏ cả khi focus đang ở bảng emoji). */
  function addEmoji(emoji: string) {
    const el = bodyRef.current;
    const start = el?.selectionStart ?? text.length;
    const end = el?.selectionEnd ?? start;
    const next = insertEmoji(text, start, end, emoji, POST_BODY_MAX);
    if (!next) {
      setLocalError(`Bài đăng tối đa ${POST_BODY_MAX} ký tự.`);
      return;
    }
    setLocalError(null);
    caretAfterRender.current = next.caret;
    setText(next.text);
  }

  function removeImage(index: number) {
    setLocalError(null);
    setImages((prev) => prev.filter((_, i) => i !== index));
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    // Không dùng prop `action`: React 19 tự xoá form sau action kể cả khi action báo lỗi.
    e.preventDefault();
    if (busy || text.trim() === '') return;
    setLocalError(null);

    startUpload(async () => {
      // Ảnh đi thẳng từ trình duyệt lên Storage (RLS chỉ cho ghi vào thư mục của mình),
      // nên server action chỉ nhận đường dẫn: không vướng giới hạn body 4,5 MB của Vercel.
      const planned: { file: File; path: string }[] = [];
      for (const { file } of images) {
        const check = checkPostImage(file);
        if (!check.ok) {
          setLocalError(check.error);
          return;
        }
        planned.push({ file, path: newImagePath(userId, check.ext) });
      }

      // Tải song song; một ảnh lỗi thì gỡ những ảnh đã lên để không có ảnh mồ côi.
      const storage = supabaseBrowser().storage.from(POST_IMAGE_BUCKET);
      const results = await Promise.all(
        planned.map(({ file, path }) =>
          storage.upload(path, file, { contentType: file.type, upsert: false }),
        ),
      );
      if (results.some((r) => r.error)) {
        const uploaded = planned.filter((_, i) => !results[i]?.error).map((p) => p.path);
        if (uploaded.length > 0) await storage.remove(uploaded);
        setLocalError('Không tải được ảnh lên. Thử lại sau.');
        return;
      }

      const form = new FormData();
      form.set('body', text);
      form.set('kind', canPromote ? kind : 'moment');
      form.set('placeId', place?.id ?? '');
      for (const { path } of planned) form.append('imagePaths', path);
      dispatch(form);
    });
  }

  const error = localError ?? (busy ? null : state.error);
  const showMeta = Boolean(place) || canPromote || text.length > POST_BODY_MAX - 200;

  return (
    <form onSubmit={onSubmit} className={styles.composer} aria-busy={busy}>
      {/* Một hàng: avatar | ô nhập | ảnh | emoji | địa điểm | Đăng. */}
      <div className={styles.composerTop}>
        {avatarSrc ? (
          // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
          <img src={avatarSrc} alt="" className={styles.avatar} />
        ) : (
          <span aria-hidden="true" className={styles.avatar}>
            {avatar}
          </span>
        )}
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
        <label
          className={`${styles.fileLabel} ${images.length >= POST_IMAGES_MAX ? styles.fileFull : ''}`}
          title={
            images.length >= POST_IMAGES_MAX
              ? `Đã đủ ${POST_IMAGES_MAX} ảnh`
              : 'Thêm ảnh (tối đa 4)'
          }
        >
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
            multiple
            accept="image/jpeg,image/png,image/webp"
            onChange={onFiles}
            disabled={busy || images.length >= POST_IMAGES_MAX}
          />
        </label>
        <EmojiPicker onPick={addEmoji} disabled={busy} />
        <PlacePicker places={places} selected={place} onChange={setPlace} />
        <SubmitText
          label="Đăng"
          pendingLabel={uploading && images.length > 0 ? 'Đang tải ảnh…' : 'Đang đăng…'}
          pending={busy}
          disabled={text.trim() === ''}
        />
      </div>

      {images.length > 0 && (
        <ul className={styles.preview} aria-label="Ảnh sẽ đăng">
          {images.map((img, i) => (
            <li key={img.preview} className={styles.previewItem}>
              <img src={img.preview} alt={`Ảnh ${i + 1} sẽ đăng`} />
              <button
                type="button"
                className={styles.previewRemove}
                onClick={() => removeImage(i)}
                disabled={busy}
                aria-label={`Bỏ ảnh ${i + 1}`}
              >
                ×
              </button>
            </li>
          ))}
          <li className={styles.previewCount} aria-live="polite">
            {images.length}/{POST_IMAGES_MAX}
          </li>
        </ul>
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
      {!error && !busy && text === '' && state.notice && (
        <p role="status" className={`${styles.notice} ${styles.composerError}`}>
          {state.notice} <Link href={feedHref('mine')}>Xem trong {FEED_FILTER_LABEL.mine}</Link>
        </p>
      )}
    </form>
  );
}
