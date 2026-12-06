import Link from 'next/link';
import { type ReactNode, Suspense } from 'react';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { beVietnamPro } from '@/lib/fonts';
import { fetchMe } from '@/lib/posts/api';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL } from '@/lib/supabase/config';
import { type SessionUser, currentUser } from '@/lib/supabase/server';
import styles from './app.module.css';
import { HeaderAccount } from './HeaderAccount';
import { NavLink } from './NavLink';

/** Tên lúc đăng ký (giống trigger tạo profiles), không có thì phần trước @ của email. */
function accountName(user: { email?: string; user_metadata?: Record<string, unknown> }): string {
  const meta = user.user_metadata ?? {};
  for (const key of ['full_name', 'name']) {
    const v = meta[key];
    if (typeof v === 'string' && v.trim()) return v.trim().slice(0, 40);
  }
  return user.email?.split('@')[0] || 'Bạn';
}

/**
 * Thẻ tài khoản với tên và ảnh mới nhất từ `GET /me`; api lỗi thì dùng tên lúc đăng ký và chữ
 * cái đầu. Nằm trong Suspense nên header và trang không phải chờ api.
 */
async function AccountCard({ user }: { user: SessionUser }) {
  const me = await fetchMe().catch(() => null);
  return (
    <HeaderAccount
      email={user.email ?? ''}
      name={me?.displayName || accountName(user)}
      avatarSrc={avatarUrl(SUPABASE_URL, me?.avatarPath ?? null)}
    />
  );
}

export default async function AppLayout({ children }: { children: ReactNode }) {
  const user = await currentUser();

  return (
    <div className={`${styles.shell} ${beVietnamPro.className}`}>
      <header className={styles.header}>
        <Link href="/" className={styles.brand}>
          <span className={styles.brandMark}>
            <svg
              aria-hidden="true"
              width="20"
              height="20"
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
          </span>
          AI Travel Planner
        </Link>
        <nav aria-label="Điều hướng chính" className={styles.nav}>
          <NavLink href="/explore" match={['/places']} className={styles.navLink}>
            Khám phá
          </NavLink>
          <NavLink href="/community" className={styles.navLink}>
            Cộng đồng
          </NavLink>
          <NavLink href="/trips/new" match={['/trips']} className={styles.navLink}>
            Lập lịch
          </NavLink>
        </nav>
        {user ? (
          <Suspense
            fallback={
              <HeaderAccount email={user.email ?? ''} name={accountName(user)} avatarSrc={null} />
            }
          >
            <AccountCard user={user} />
          </Suspense>
        ) : (
          <Link href={SIGN_IN_PATH} className={styles.primaryButton}>
            Đăng nhập
          </Link>
        )}
      </header>
      {children}
    </div>
  );
}
