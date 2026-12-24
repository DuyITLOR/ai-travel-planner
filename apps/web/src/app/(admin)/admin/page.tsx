import Link from 'next/link';
import { fetchAdminOverview } from '@/lib/admin/api';
import {
  ADMIN_BUSINESSES_PATH,
  ADMIN_PLACE_REPORTS_HREF,
  ADMIN_POSTS_PATH,
  ADMIN_REPORTS_PATH,
} from '@/lib/auth/routes';
import styles from './admin.module.css';
import { LOAD_FAILED, isAdminCaller, load } from './load';
import { ReadOnlyNote } from './ReadOnlyNote';

/** Tổng quan: các việc đang chờ (docs/contract/admin.md mục 5.1). Observer cũng đọc được, chỉ xem. */
export default async function AdminOverviewPage() {
  const [admin, overview] = await Promise.all([
    isAdminCaller(),
    load('overview', fetchAdminOverview()),
  ]);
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
      label: 'Báo cáo người dùng chưa xử lý',
      hint: 'Báo cáo người dùng từ Bạn đồng hành',
    },
    {
      href: ADMIN_PLACE_REPORTS_HREF,
      count: overview.openPlaceReports,
      label: 'Báo cáo địa điểm chưa xử lý',
      hint: 'Giá, giờ mở cửa, địa chỉ… bị báo sai',
    },
  ];

  return (
    <section aria-labelledby="admin-overview" className={styles.block}>
      <h2 id="admin-overview" className={styles.blockTitle}>
        Tổng quan
      </h2>
      <p className={styles.meta}>Các việc đang chờ admin xử lý. Bấm vào một ô để mở danh sách.</p>
      {!admin && <ReadOnlyNote />}
      <div className={styles.cards}>
        {cards.map((c) => (
          <Link key={c.href} href={c.href} className={styles.countCard}>
            <span className={styles.count}>{c.count}</span>
            <span className={styles.countLabel}>{c.label}</span>
            <span className={styles.countHint}>{c.hint}</span>
          </Link>
        ))}
      </div>
    </section>
  );
}
