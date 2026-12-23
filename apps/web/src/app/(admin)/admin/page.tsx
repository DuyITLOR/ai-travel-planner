import Link from 'next/link';
import { fetchAdminOverview } from '@/lib/admin/api';
import { ADMIN_BUSINESSES_PATH, ADMIN_POSTS_PATH, ADMIN_REPORTS_PATH } from '@/lib/auth/routes';
import styles from './admin.module.css';
import { LOAD_FAILED, load } from './load';

/** Tổng quan: ba việc đang chờ (docs/contract/admin.md mục 5.1). */
export default async function AdminOverviewPage() {
  const overview = await load('overview', fetchAdminOverview());
  if (!overview) {
    return (
      <p role="alert" className={styles.empty}>
        {LOAD_FAILED}
      </p>
    );
  }

  const cards = [
    {
      href: ADMIN_POSTS_PATH,
      count: overview.pendingPosts,
      label: 'Bài quảng bá chờ duyệt',
      hint: 'Duyệt hoặc từ chối kèm lý do',
    },
    {
      href: ADMIN_BUSINESSES_PATH,
      count: overview.pendingApplications,
      label: 'Đơn doanh nghiệp chờ duyệt',
      hint: 'Cấp quyền đăng bài quảng bá',
    },
    {
      href: ADMIN_REPORTS_PATH,
      count: overview.openReports,
      label: 'Báo cáo chưa xử lý',
      hint: 'Báo cáo người dùng từ Bạn đồng hành',
    },
  ];

  return (
    <section aria-label="Việc đang chờ" className={styles.cards}>
      {cards.map((c) => (
        <Link key={c.href} href={c.href} className={styles.countCard}>
          <span className={styles.count}>{c.count}</span>
          <span className={styles.countLabel}>{c.label}</span>
          <span className={styles.countHint}>{c.hint}</span>
        </Link>
      ))}
    </section>
  );
}
