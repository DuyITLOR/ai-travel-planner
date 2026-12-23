import type { Metadata } from 'next';
import { cookies } from 'next/headers';
import Link from 'next/link';
import { notFound, unstable_rethrow } from 'next/navigation';
import type { ReactNode } from 'react';
import { DataCredits } from '@/components/DataCredits';
import { ArrowLeftIcon } from '@/components/icons/ArrowLeftIcon';
import { BuildingIcon } from '@/components/icons/BuildingIcon';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { FlagIcon } from '@/components/icons/FlagIcon';
import { GridIcon } from '@/components/icons/GridIcon';
import { TagIcon } from '@/components/icons/TagIcon';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import { LogoMark } from '@/components/LogoMark';
import {
  ADMIN_AGENT_PATH,
  ADMIN_BUSINESSES_PATH,
  ADMIN_METRICS_PATH,
  ADMIN_PATH,
  ADMIN_POSTS_PATH,
  ADMIN_REPORTS_PATH,
  EXPLORE_PATH,
} from '@/lib/auth/routes';
import { beVietnamPro, lora } from '@/lib/fonts';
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

export const metadata: Metadata = { title: 'Quản trị · AI Travel Planner' };

/**
 * Khu quản trị là một màn riêng: thanh bên riêng (các mục quản trị và lối về app), không dùng thanh
 * bên của người dùng. Khung, nút thu gọn và thẻ tài khoản dùng lại của `(app)`.
 *
 * Chỉ admin (`GET /me` có `isAdmin`) thấy các trang này; người khác nhận 404 như trang không có,
 * giống `403 not-admin` của api không cho biết gì thêm (docs/contract/admin.md mục 2).
 */
export default async function AdminLayout({ children }: { children: ReactNode }) {
  if (!isSupabaseConfigured) notFound();
  const user = await currentUser();
  if (!user) notFound();
  const me = await fetchMe().catch((e: unknown) => {
    unstable_rethrow(e);
    return null;
  });
  if (!me?.isAdmin) notFound();

  const sidebar = parseSidebarState((await cookies()).get(SIDEBAR_COOKIE)?.value);
  const name = me.displayName || user.email?.split('@')[0] || 'Admin';

  return (
    <AppShell
      initial={sidebar}
      className={`${appStyles.shell} ${styles.shell} ${beVietnamPro.className}`}
    >
      <aside id="app-sidebar" className={appStyles.sidebar}>
        <div className={appStyles.sideHead}>
          <Link href={ADMIN_PATH} className={appStyles.brand}>
            <LogoMark size={32} className={appStyles.brandMark} />
            <span className={`${appStyles.brandText} ${styles.brandText}`}>
              Quản trị
              <span className={styles.brandSub}>AI Travel Planner</span>
            </span>
          </Link>
          <SidebarToggle className={appStyles.sideToggle} />
        </div>
        <nav aria-label="Mục quản trị" className={appStyles.nav}>
          <NavLink
            href={ADMIN_PATH}
            exclude={[
              ADMIN_POSTS_PATH,
              ADMIN_BUSINESSES_PATH,
              ADMIN_REPORTS_PATH,
              ADMIN_AGENT_PATH,
              ADMIN_METRICS_PATH,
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
          <NavLink href={ADMIN_AGENT_PATH} className={appStyles.navLink}>
            <SparkleIcon size={22} />
            <span className={appStyles.navLabel}>Nhật ký Agent</span>
          </NavLink>
          <NavLink href={ADMIN_METRICS_PATH} className={appStyles.navLink}>
            <ClockIcon size={22} />
            <span className={appStyles.navLabel}>Chỉ số</span>
          </NavLink>
        </nav>
        <Link href={EXPLORE_PATH} className={`${appStyles.navLink} ${styles.backLink}`}>
          <ArrowLeftIcon size={22} />
          <span className={appStyles.navLabel}>Về trang người dùng</span>
        </Link>
      </aside>
      <div className={appStyles.content}>
        <div className={appStyles.topbar}>
          <HeaderAccount
            email={user.email ?? ''}
            name={name}
            avatarSrc={avatarUrl(SUPABASE_URL, me.avatarPath ?? null)}
          />
        </div>
        <main className={appStyles.main}>
          <header className={styles.head}>
            <h1 className={`${styles.title} ${lora.className}`}>Quản trị</h1>
          </header>
          {children}
        </main>
        <DataCredits />
      </div>
    </AppShell>
  );
}
