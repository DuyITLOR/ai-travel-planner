import type { Metadata } from 'next';
import { cookies } from 'next/headers';
import Link from 'next/link';
import { notFound, unstable_rethrow } from 'next/navigation';
import type { ReactNode } from 'react';
import { DataCredits } from '@/components/DataCredits';
import { ArrowLeftIcon } from '@/components/icons/ArrowLeftIcon';
import { BuildingIcon } from '@/components/icons/BuildingIcon';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { FilterIcon } from '@/components/icons/FilterIcon';
import { FlagIcon } from '@/components/icons/FlagIcon';
import { GridIcon } from '@/components/icons/GridIcon';
import { TagIcon } from '@/components/icons/TagIcon';
import { RouteIcon } from '@/components/icons/RouteIcon';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import { LogoMark } from '@/components/LogoMark';
import {
  ADMIN_AGENT_PATH,
  ADMIN_BUSINESSES_PATH,
  ADMIN_LOGS_PATH,
  ADMIN_METRICS_PATH,
  ADMIN_PATH,
  ADMIN_POSTS_PATH,
  ADMIN_REPORTS_PATH,
  ADMIN_SESSIONS_PATH,
  EXPLORE_PATH,
} from '@/lib/auth/routes';
import { inter } from '@/lib/fonts';
import { fetchMe } from '@/lib/posts/api';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import { SIDEBAR_COOKIE, parseSidebarState } from '@/lib/ui/sidebar';
import appStyles from '@/app/(app)/app.module.css';
import { AppShell } from '@/app/(app)/AppShell';
import { HeaderAccount } from '@/app/(app)/HeaderAccount';
import { NavLink } from '@/app/(app)/NavLink';
import { SidebarToggle } from '@/app/(app)/SidebarToggle';
import styles from './admin.module.css';
import { AdminCrumb } from './AdminCrumb';

export const metadata: Metadata = { title: 'Quản trị · AI Travel Planner' };

/**
 * Khu quản trị là một màn riêng: thanh bên riêng (các mục quản trị và lối về app), không dùng thanh
 * bên của người dùng. Khung, nút thu gọn và thẻ tài khoản dùng lại của `(app)`.
 *
 * Chỉ admin (`GET /me` có `isAdmin`) và observer (`isObserver`) thấy các trang này; người khác nhận 404
 * như trang không có, giống `403 not-admin` của api không cho biết gì thêm (docs/contract/admin.md mục 2).
 * Observer chỉ đọc 5.13–5.18: thanh bên chỉ có các trang quan sát, các trang khác tự trả 404 (`requireAdmin`).
 */
export default async function AdminLayout({ children }: { children: ReactNode }) {
  if (!isSupabaseConfigured) notFound();
  const user = await currentUser();
  if (!user) notFound();
  const me = await fetchMe().catch((e: unknown) => {
    unstable_rethrow(e);
    return null;
  });
  if (!me || !(me.isAdmin || me.isObserver)) notFound();
  const admin = me.isAdmin;

  const sidebar = parseSidebarState((await cookies()).get(SIDEBAR_COOKIE)?.value);
  const name = me.displayName || user.email?.split('@')[0] || 'Admin';

  return (
    <AppShell initial={sidebar} className={`${appStyles.shell} ${styles.shell} ${inter.className}`}>
      <aside id="app-sidebar" className={appStyles.sidebar}>
        <div className={appStyles.sideHead}>
          <Link href={admin ? ADMIN_PATH : ADMIN_AGENT_PATH} className={appStyles.brand}>
            <LogoMark size={32} className={appStyles.brandMark} />
            <span className={`${appStyles.brandText} ${styles.brandText}`}>
              AI Travel Planner
              <span className={styles.brandSub}>
                {admin ? 'Quản trị hệ thống' : 'Chế độ chỉ xem'}
              </span>
            </span>
          </Link>
          <SidebarToggle className={appStyles.sideToggle} />
        </div>
        <nav aria-label="Mục quản trị" className={appStyles.nav}>
          {admin && (
            <>
              <NavLink
                href={ADMIN_PATH}
                exclude={[
                  ADMIN_POSTS_PATH,
                  ADMIN_BUSINESSES_PATH,
                  ADMIN_REPORTS_PATH,
                  ADMIN_AGENT_PATH,
                  ADMIN_METRICS_PATH,
                  ADMIN_SESSIONS_PATH,
                  ADMIN_LOGS_PATH,
                ]}
                className={appStyles.navLink}
              >
                <GridIcon size={22} />
                <span className={appStyles.navLabel}>Tổng quan</span>
              </NavLink>
              <NavLink href={ADMIN_POSTS_PATH} className={appStyles.navLink}>
                <TagIcon size={22} />
                <span className={appStyles.navLabel}>Bài quảng bá</span>
              </NavLink>
              <NavLink href={ADMIN_BUSINESSES_PATH} className={appStyles.navLink}>
                <BuildingIcon size={22} />
                <span className={appStyles.navLabel}>Doanh nghiệp</span>
              </NavLink>
              <NavLink href={ADMIN_REPORTS_PATH} className={appStyles.navLink}>
                <FlagIcon size={22} />
                <span className={appStyles.navLabel}>Báo cáo</span>
              </NavLink>
            </>
          )}
          <NavLink href={ADMIN_AGENT_PATH} className={appStyles.navLink}>
            <SparkleIcon size={22} />
            <span className={appStyles.navLabel}>Nhật ký Agent</span>
          </NavLink>
          <NavLink href={ADMIN_METRICS_PATH} className={appStyles.navLink}>
            <ClockIcon size={22} />
            <span className={appStyles.navLabel}>Chỉ số</span>
          </NavLink>
          <NavLink href={ADMIN_SESSIONS_PATH} className={appStyles.navLink}>
            <RouteIcon size={22} />
            <span className={appStyles.navLabel}>Phiên lập lịch</span>
          </NavLink>
          <NavLink href={ADMIN_LOGS_PATH} className={appStyles.navLink}>
            <FilterIcon size={22} />
            <span className={appStyles.navLabel}>Log hệ thống</span>
          </NavLink>
        </nav>
        <Link href={EXPLORE_PATH} className={`${appStyles.navLink} ${styles.backLink}`}>
          <ArrowLeftIcon size={22} />
          <span className={appStyles.navLabel}>Về trang người dùng</span>
        </Link>
      </aside>
      <div className={appStyles.content}>
        <div className={`${appStyles.topbar} ${styles.topbar}`}>
          <AdminCrumb />
          <div className={styles.topRight}>
            <span
              className={`${styles.roleBadge} ${admin ? '' : styles.roleObserver}`}
              title={
                admin
                  ? 'Admin: đọc và thao tác mọi thứ'
                  : 'Observer: chỉ đọc log, trace, chỉ số và phiên lập lịch; không đổi được gì'
              }
            >
              {admin ? 'Admin' : 'Observer · chỉ xem'}
            </span>
            <HeaderAccount
              email={user.email ?? ''}
              name={name}
              avatarSrc={avatarUrl(SUPABASE_URL, me.avatarPath ?? null)}
            />
          </div>
        </div>
        <main className={`${appStyles.main} ${styles.main}`}>{children}</main>
        <div className={styles.credits}>
          <DataCredits />
        </div>
      </div>
    </AppShell>
  );
}
