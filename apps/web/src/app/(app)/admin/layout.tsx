import type { Metadata } from 'next';
import { notFound, unstable_rethrow } from 'next/navigation';
import type { ReactNode } from 'react';
import {
  ADMIN_BUSINESSES_PATH,
  ADMIN_PATH,
  ADMIN_POSTS_PATH,
  ADMIN_REPORTS_PATH,
} from '@/lib/auth/routes';
import { lora } from '@/lib/fonts';
import { fetchMe } from '@/lib/posts/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import appStyles from '../app.module.css';
import { NavLink } from '../NavLink';
import styles from './admin.module.css';

export const metadata: Metadata = { title: 'Quản trị · AI Travel Planner' };

/**
 * Chỉ admin (`GET /me` có `isAdmin`) thấy các trang này; người khác nhận 404 như trang không có,
 * giống `403 not-admin` của api không cho biết gì thêm (docs/contract/admin.md mục 2).
 */
export default async function AdminLayout({ children }: { children: ReactNode }) {
  if (!isSupabaseConfigured) notFound();
  const me = await fetchMe().catch((e: unknown) => {
    unstable_rethrow(e);
    return null;
  });
  if (!me?.isAdmin) notFound();

  return (
    <main className={appStyles.main}>
      <header className={styles.head}>
        <h1 className={`${styles.title} ${lora.className}`}>Quản trị</h1>
        <nav aria-label="Mục quản trị" className={styles.sections}>
          <NavLink
            href={ADMIN_PATH}
            exclude={[ADMIN_POSTS_PATH, ADMIN_BUSINESSES_PATH, ADMIN_REPORTS_PATH]}
            className={styles.section}
          >
            Tổng quan
          </NavLink>
          <NavLink href={ADMIN_POSTS_PATH} className={styles.section}>
            Bài quảng bá
          </NavLink>
          <NavLink href={ADMIN_BUSINESSES_PATH} className={styles.section}>
            Doanh nghiệp
          </NavLink>
          <NavLink href={ADMIN_REPORTS_PATH} className={styles.section}>
            Báo cáo
          </NavLink>
        </nav>
      </header>
      {children}
    </main>
  );
}
