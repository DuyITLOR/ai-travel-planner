'use client';

import Link from 'next/link';
import { useEffect, useId, useRef, useState } from 'react';
import { ADMIN_PATH, TRAVEL_PROFILE_PATH } from '@/lib/auth/routes';
import styles from './app.module.css';

// Thẻ tài khoản ở góc header: ảnh đại diện, tên, @tên-email và nút ⋯ mở menu (hồ sơ, quản trị
// khi là admin, đăng xuất).
// Tên và ảnh lấy từ `GET /me` ở layout; lưu hồ sơ xong, saveIdentity làm mới layout.

export function HeaderAccount({
  email,
  name,
  avatarSrc,
  isAdmin = false,
}: {
  email: string;
  name: string;
  /** URL ảnh đại diện, `null` khi chưa có. */
  avatarSrc: string | null;
  /** `GET /me` có `isAdmin` hoặc `isObserver`: thêm mục Quản trị. */
  isAdmin?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const menuId = useId();

  // Menu đóng khi bấm ra ngoài hoặc nhấn Esc (Esc trả focus về nút ⋯).
  useEffect(() => {
    if (!open) return;
    const onPointer = (e: PointerEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
        buttonRef.current?.focus();
      }
    };
    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const handle = `@${email.split('@')[0]}`;

  return (
    <div ref={rootRef} className={styles.accountCard}>
      <Link href={TRAVEL_PROFILE_PATH} className={styles.accountLink} title="Hồ sơ của bạn">
        {avatarSrc ? (
          // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
          <img src={avatarSrc} alt="" className={styles.accountAvatar} />
        ) : (
          <span className={styles.accountAvatar} aria-hidden="true">
            {(name.trim() || '?').charAt(0).toUpperCase()}
          </span>
        )}
        <span className={styles.accountText}>
          <span className={styles.accountName}>{name}</span>
          <span className={styles.accountHandle}>{handle}</span>
        </span>
      </Link>

      <button
        ref={buttonRef}
        type="button"
        className={styles.accountMore}
        aria-label="Tuỳ chọn tài khoản"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        onClick={() => setOpen((v) => !v)}
      >
        <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="currentColor">
          <circle cx="5" cy="12" r="2" />
          <circle cx="12" cy="12" r="2" />
          <circle cx="19" cy="12" r="2" />
        </svg>
      </button>

      {open && (
        <div id={menuId} role="menu" className={styles.accountMenu}>
          <Link
            href={TRAVEL_PROFILE_PATH}
            role="menuitem"
            className={styles.accountMenuItem}
            onClick={() => setOpen(false)}
          >
            Hồ sơ của bạn
          </Link>
          {isAdmin && (
            <Link
              href={ADMIN_PATH}
              role="menuitem"
              className={styles.accountMenuItem}
              onClick={() => setOpen(false)}
            >
              Quản trị
            </Link>
          )}
          <form action="/auth/sign-out" method="post">
            <button
              type="submit"
              role="menuitem"
              className={`${styles.accountMenuItem} ${styles.accountMenuDanger}`}
            >
              Đăng xuất {handle}
            </button>
          </form>
        </div>
      )}
    </div>
  );
}
