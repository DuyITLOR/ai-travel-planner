import Image from 'next/image';
import Link from 'next/link';
import { type ReactNode, Suspense } from 'react';
import { CalendarIcon } from '@/components/icons/CalendarIcon';
import { HomeIcon } from '@/components/icons/HomeIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { RouteIcon } from '@/components/icons/RouteIcon';
import { LogoMark } from '@/components/LogoMark';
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
      <aside className={styles.sidebar}>
        <Link href="/" className={styles.brand}>
          <LogoMark className={styles.brandMark} />
          AI Travel Planner
        </Link>
        <nav aria-label="Điều hướng chính" className={styles.nav}>
          <NavLink href="/explore" match={['/places']} className={styles.navLink}>
            <HomeIcon size={22} />
            Khám phá
          </NavLink>
          <NavLink href="/community" className={styles.navLink}>
            <UsersIcon size={22} />
            Cộng đồng
          </NavLink>
          <NavLink href="/trips/new" match={['/trips']} className={styles.navLink}>
            <CalendarIcon size={22} />
            Lập lịch
          </NavLink>
          <NavLink href="/itinerary" className={styles.navLink}>
            <RouteIcon size={22} />
            Lịch trình
          </NavLink>
        </nav>
        {/* Tranh trang trí (ChatGPT vẽ); nửa trên của tranh trùng màu kem của thẻ. */}
        <div className={styles.sideArt} aria-hidden="true">
          <Image src="/images/sidebar-alley.webp" alt="" fill sizes="256px" />
        </div>
      </aside>
      <div className={styles.content}>
        <div className={styles.topbar}>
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
        </div>
        {children}
      </div>
    </div>
  );
}
