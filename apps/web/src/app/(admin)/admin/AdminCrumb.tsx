'use client';

import { usePathname } from 'next/navigation';
import {
  ADMIN_AGENT_PATH,
  ADMIN_BUSINESSES_PATH,
  ADMIN_LOGS_PATH,
  ADMIN_METRICS_PATH,
  ADMIN_PATH,
  ADMIN_POSTS_PATH,
  ADMIN_REPORTS_PATH,
  ADMIN_SESSIONS_PATH,
} from '@/lib/auth/routes';
import styles from './admin.module.css';

/** Mục của thanh bên ứng với đường dẫn; trang con (một cuộc chat Agent) thuộc mục cha. */
const SECTIONS: readonly (readonly [string, string])[] = [
  [ADMIN_POSTS_PATH, 'Bài quảng bá'],
  [ADMIN_BUSINESSES_PATH, 'Doanh nghiệp'],
  [ADMIN_REPORTS_PATH, 'Báo cáo'],
  [ADMIN_AGENT_PATH, 'Nhật ký Agent'],
  [ADMIN_METRICS_PATH, 'Chỉ số'],
  [ADMIN_SESSIONS_PATH, 'Phiên lập lịch'],
  [ADMIN_LOGS_PATH, 'Log hệ thống'],
];

export function sectionOf(pathname: string): string {
  for (const [path, label] of SECTIONS) {
    if (pathname === path || pathname.startsWith(`${path}/`)) return label;
  }
  return 'Tổng quan';
}

/** Tiêu đề của thanh trên: "Bảng quản trị / <mục đang mở>". */
export function AdminCrumb() {
  const pathname = usePathname() ?? ADMIN_PATH;
  return (
    <h1 className={styles.title}>
      <span className={styles.titleMark} aria-hidden="true" />
      <span className={styles.crumbRoot}>Bảng quản trị</span>
      <span className={styles.crumbSep} aria-hidden="true">
        /
      </span>
      <span>{sectionOf(pathname)}</span>
    </h1>
  );
}
