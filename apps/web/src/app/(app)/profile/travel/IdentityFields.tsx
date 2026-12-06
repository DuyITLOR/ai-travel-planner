'use client';

import { type Dispatch, type SetStateAction, useEffect, useRef, useState } from 'react';
import { BIO_MAX, DISPLAY_NAME_MAX, fileToAvatar } from '@/lib/profile/identity';
import { Avatar } from './Avatar';
import styles from './travel.module.css';

// Khối "Thông tin cá nhân" trên form: ảnh đại diện, tên, giới thiệu. Ô nhập có điều khiển và tên
// bắt đầu bằng `id-`: action của hồ sơ du lịch không đọc chúng. Khi bấm Lưu, form tải ảnh mới lên
// bucket `avatars` rồi gọi saveIdentity (identityActions.ts).

/** Bản nháp trên form. Ảnh mới chỉ tải lên khi bấm Lưu. */
export type IdentityDraft = {
  displayName: string;
  bio: string;
  /** Ảnh đang lưu trên server (URL công khai), `null` khi chưa có. */
  savedAvatar: string | null;
  /** Ảnh vừa chọn, đã cắt vuông và nén; `null` khi không đổi. */
  pendingAvatar: Blob | null;
  /** Bấm "Gỡ ảnh" với ảnh đang lưu. */
  removeAvatar: boolean;
};

export function IdentityFields({
  value,
  onChange,
  onBusyChange,
}: {
  value: IdentityDraft;
  onChange: Dispatch<SetStateAction<IdentityDraft>>;
  /** Đang cắt và nén ảnh vừa chọn: form tạm khoá nút Lưu. */
  onBusyChange?: (busy: boolean) => void;
}) {
  const fileRef = useRef<HTMLInputElement>(null);
  const [avatarError, setAvatarError] = useState<string | null>(null);
  const [busy, setBusyState] = useState(false);
  const setBusy = (next: boolean) => {
    setBusyState(next);
    onBusyChange?.(next);
  };

  async function pick(file: File | undefined) {
    if (!file) return;
    setBusy(true);
    setAvatarError(null);
    try {
      const pendingAvatar = await fileToAvatar(file);
      // Cập nhật theo bản nháp mới nhất: trong lúc xử lý ảnh người dùng có thể vẫn đang gõ.
      onChange((d) => ({ ...d, pendingAvatar, removeAvatar: false }));
    } catch (e) {
      setAvatarError(e instanceof Error ? e.message : 'Không đọc được ảnh này.');
    } finally {
      setBusy(false);
      // Cho phép chọn lại cùng một file sau khi gỡ.
      if (fileRef.current) fileRef.current.value = '';
    }
  }

  const name = value.displayName;
  const bio = value.bio;

  // URL xem trước cho ảnh vừa chọn; giải phóng khi đổi ảnh khác hoặc rời form.
  const [preview, setPreview] = useState<string | null>(null);
  useEffect(() => {
    if (!value.pendingAvatar) {
      setPreview(null);
      return;
    }
    const url = URL.createObjectURL(value.pendingAvatar);
    setPreview(url);
    return () => URL.revokeObjectURL(url);
  }, [value.pendingAvatar]);
  const shown = preview ?? (value.removeAvatar ? null : value.savedAvatar);

  return (
    <section className={styles.section} aria-labelledby="id-heading">
      <div className={styles.sectionHead}>
        <h2 id="id-heading" className={styles.sectionTitle}>
          Thông tin cá nhân
        </h2>
        <p className={styles.sectionHint}>Tên, vài dòng giới thiệu và ảnh đại diện.</p>
      </div>

      <div className={styles.identity}>
        <div className={styles.avatarPicker}>
          <Avatar src={shown} name={name} size="large" />
          <div className={styles.avatarActions}>
            <button
              type="button"
              className={styles.smallButton}
              onClick={() => fileRef.current?.click()}
              disabled={busy}
            >
              {busy ? 'Đang xử lý…' : shown ? 'Đổi ảnh' : 'Tải ảnh lên'}
            </button>
            {shown && (
              <button
                type="button"
                className={`${styles.smallButton} ${styles.ghost}`}
                onClick={() => onChange((d) => ({ ...d, pendingAvatar: null, removeAvatar: true }))}
              >
                Gỡ ảnh
              </button>
            )}
          </div>
          <input
            ref={fileRef}
            type="file"
            name="id-avatar"
            accept="image/jpeg,image/png,image/webp,image/gif"
            className={styles.srOnly}
            tabIndex={-1}
            aria-hidden="true"
            onChange={(e) => pick(e.currentTarget.files?.[0])}
          />
          {avatarError ? (
            <p role="alert" className={styles.fieldError}>
              {avatarError}
            </p>
          ) : (
            <p className={styles.fieldHint}>Ảnh được cắt vuông, tối đa 8 MB.</p>
          )}
        </div>

        <div className={styles.identityText}>
          <label className={styles.field}>
            <span className={styles.legend}>Tên hiển thị</span>
            <input
              type="text"
              name="id-displayName"
              value={name}
              required
              maxLength={DISPLAY_NAME_MAX}
              autoComplete="nickname"
              onChange={(e) => {
                const displayName = e.currentTarget.value;
                onChange((d) => ({ ...d, displayName }));
              }}
              className={styles.input}
            />
            <span className={styles.fieldHint}>
              Hiện trên bài đăng và bình luận của bạn. {name.length}/{DISPLAY_NAME_MAX}
            </span>
          </label>

          <label className={styles.field}>
            <span className={styles.legend}>Giới thiệu</span>
            <textarea
              name="id-bio"
              value={bio}
              maxLength={BIO_MAX}
              rows={3}
              placeholder="VD: Mê cà phê sáng và chợ đêm, thích đi nhóm nhỏ cuối tuần."
              onChange={(e) => {
                const bio = e.currentTarget.value;
                onChange((d) => ({ ...d, bio }));
              }}
              className={`${styles.input} ${styles.textarea}`}
            />
            <span className={styles.fieldHint}>
              {bio.length}/{BIO_MAX}
            </span>
          </label>
        </div>
      </div>
    </section>
  );
}
