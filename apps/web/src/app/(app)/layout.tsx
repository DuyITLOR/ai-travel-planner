import { cookies } from 'next/headers';
import Image from 'next/image';
import Link from 'next/link';
import { type ReactNode, Suspense } from 'react';
import { DataCredits } from '@/components/DataCredits';
import { BookmarkIcon } from '@/components/icons/BookmarkIcon';
import { ChatIcon } from '@/components/icons/ChatIcon';
import { FlagIcon } from '@/components/icons/FlagIcon';
import { HomeIcon } from '@/components/icons/HomeIcon';
import { UserPlusIcon } from '@/components/icons/UserPlusIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { RouteIcon } from '@/components/icons/RouteIcon';
import { ShieldIcon } from '@/components/icons/ShieldIcon';
import { LogoMark } from '@/components/LogoMark';
import {
  ADMIN_PATH,
  COMPANIONS_PATH,
  ITINERARY_PATH,
  MESSAGES_PATH,
  NOTEBOOK_PATH,
  SIGN_IN_PATH,
  TRIPS_PATH,
} from '@/lib/auth/routes';
import { beVietnamPro } from '@/lib/fonts';
import { fetchMe } from '@/lib/posts/api';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL } from '@/lib/supabase/config';
import { SIDEBAR_COOKIE, parseSidebarState } from '@/lib/ui/sidebar';
import { type SessionUser, currentUser } from '@/lib/supabase/server';
import styles from './app.module.css';
import { AppShell } from './AppShell';
import { HeaderAccount } from './HeaderAccount';
import { NavLink } from './NavLink';
import { SidebarToggle } from './SidebarToggle';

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
      isAdmin={(me?.isAdmin ?? false) || (me?.isObserver ?? false)}
    />
  );
}

/** Mục Quản trị của thanh bên, cho admin và người quan sát (họ vào `/admin/agent`). Cùng `GET /me` (đã cache) với thẻ tài khoản. */
async function AdminNavLink() {
  const me = await fetchMe().catch(() => null);
  if (!me?.isAdmin && !me?.isObserver) return null;
  return (
    <NavLink href={ADMIN_PATH} className={styles.navLink}>
      <ShieldIcon size={22} />
      <span className={styles.navLabel}>Quản trị</span>
    </NavLink>
  );
}

export default async function AppLayout({ children }: { children: ReactNode }) {
  const user = await currentUser();
  const sidebar = parseSidebarState((await cookies()).get(SIDEBAR_COOKIE)?.value);

  return (
    <AppShell initial={sidebar} className={`${styles.shell} ${beVietnamPro.className}`}>
      <aside id="app-sidebar" className={`${styles.sidebar} ${styles.floatSidebar}`}>
        <div className={styles.sideHead}>
          <Link href="/" className={styles.brand}>
            <LogoMark size={32} className={styles.brandMark} />
            <span className={styles.brandText}>AI Travel Planner</span>
          </Link>
          <SidebarToggle className={styles.sideToggle} />
        </div>
        <nav aria-label="Điều hướng chính" className={styles.nav}>
          <div role="group" aria-labelledby="nav-trip" className={styles.navGroup}>
            <span id="nav-trip" className={styles.navSection}>
              Du lịch
            </span>
            <NavLink href="/explore" match={['/places']} className={styles.navLink}>
              <HomeIcon size={22} />
              <span className={styles.navLabel}>Khám phá</span>
            </NavLink>
            {/* Chat với Agent (/trips/new) là phần phụ của Lịch trình, mở từ trang Lịch trình; phần
                còn lại của /trips là mục Nhóm. */}
            <NavLink href={ITINERARY_PATH} match={['/trips/new']} className={styles.navLink}>
              <RouteIcon size={22} />
              <span className={styles.navLabel}>Lịch trình</span>
            </NavLink>
            <NavLink href={NOTEBOOK_PATH} className={styles.navLink}>
              <BookmarkIcon size={22} />
              <span className={styles.navLabel}>Sổ địa điểm</span>
            </NavLink>
            <NavLink href={TRIPS_PATH} exclude={['/trips/new']} className={styles.navLink}>
              <FlagIcon size={22} />
              <span className={styles.navLabel}>Nhóm</span>
            </NavLink>
          </div>
          <div role="group" aria-labelledby="nav-social" className={styles.navGroup}>
            <span id="nav-social" className={styles.navSection}>
              Kết nối
            </span>
            <NavLink href="/community" className={styles.navLink}>
              <UsersIcon size={22} />
              <span className={styles.navLabel}>Cộng đồng</span>
            </NavLink>
            <NavLink href={COMPANIONS_PATH} className={styles.navLink}>
              <UserPlusIcon size={22} />
              <span className={styles.navLabel}>Bạn đồng hành</span>
            </NavLink>
            <NavLink href={MESSAGES_PATH} className={styles.navLink}>
              <ChatIcon size={22} />
              <span className={styles.navLabel}>Tin nhắn</span>
            </NavLink>
            {user && (
              <Suspense fallback={null}>
                <AdminNavLink />
              </Suspense>
            )}
          </div>
        </nav>
        {/* Tấm bưu thiếp cuối thanh bên: tranh hẻm Sài Gòn (ChatGPT vẽ; nửa trên trùng màu kem của
            tấm) và lối tắt tạo lịch trình. Nằm riêng dưới các mục, không đè lên chữ. */}
        <div className={styles.sideCard}>
          <div className={styles.sideArt} aria-hidden="true">
            <Image src="/images/sidebar-alley.webp" alt="" fill sizes="260px" />
          </div>
          <p className={styles.sideCardTitle}>Cuối tuần này đi đâu?</p>
          <Link href={ITINERARY_PATH} className={styles.sideCardButton}>
            Tạo lịch trình
            <svg
              aria-hidden="true"
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M5 12h14M13 6l6 6-6 6" />
            </svg>
          </Link>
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
        <DataCredits />
      </div>
    </AppShell>
  );
}
