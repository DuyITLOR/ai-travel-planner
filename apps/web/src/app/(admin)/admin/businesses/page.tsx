import Link from 'next/link';
import { fetchAdminApplications, fetchBusinesses } from '@/lib/admin/api';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, isAdminCaller, load } from '../load';
import { ReadOnlyNote } from '../ReadOnlyNote';
import { ReviewForm } from '../ReviewForm';
import { RevokeForm } from '../RevokeForm';

/**
 * Đơn doanh nghiệp chờ duyệt và doanh nghiệp hiện có (docs/contract/admin.md mục 5.4–5.7). Observer đọc được
 * cả hai danh sách; nút duyệt và thu hồi chỉ admin thấy.
 */
export default async function AdminBusinessesPage() {
  const [admin, applications, businesses] = await Promise.all([
    isAdminCaller(),
    load('applications', fetchAdminApplications('pending')),
    load('businesses', fetchBusinesses()),
  ]);

  return (
    <>
      <section aria-labelledby="admin-applications" className={styles.block}>
        <h2 id="admin-applications" className={styles.blockTitle}>
          Đơn chờ duyệt
        </h2>
        {!applications ? (
          <p role="alert" className={styles.empty}>
            {LOAD_FAILED}
          </p>
        ) : applications.applications.length === 0 ? (
          <p className={styles.empty}>Không có đơn nào đang chờ duyệt.</p>
        ) : (
          <ul className={styles.list}>
            {applications.applications.map((a) => (
              <li key={a.id}>
                <article className={styles.item}>
                  <header className={styles.itemHead}>
                    <span className={styles.name}>{a.businessName}</span>
                    <span className={styles.meta}>
                      của {a.applicant.displayName} · nộp lúc{' '}
                      <time dateTime={a.createdAt}>{formatTime(a.createdAt)}</time>
                    </span>
                  </header>
                  <dl className={styles.facts}>
                    <dt>Liên hệ</dt>
                    <dd>{a.contact}</dd>
                    {a.detail && (
                      <>
                        <dt>Mô tả</dt>
                        <dd>{a.detail}</dd>
                      </>
                    )}
                    {a.placeId && (
                      <>
                        <dt>Địa điểm</dt>
                        <dd>
                          <Link href={`/places/${a.placeId}`}>Xem địa điểm {a.placeId}</Link>
                        </dd>
                      </>
                    )}
                  </dl>
                  {admin ? <ReviewForm target="application" id={a.id} /> : <ReadOnlyNote />}
                </article>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section aria-labelledby="admin-businesses" className={styles.block}>
        <h2 id="admin-businesses" className={styles.blockTitle}>
          Doanh nghiệp hiện có
        </h2>
        {!businesses ? (
          <p role="alert" className={styles.empty}>
            {LOAD_FAILED}
          </p>
        ) : businesses.businesses.length === 0 ? (
          <p className={styles.empty}>Chưa có tài khoản doanh nghiệp nào.</p>
        ) : (
          <ul className={styles.list}>
            {businesses.businesses.map((b) => (
              <li key={b.id} className={styles.item}>
                <div className={styles.itemHead}>
                  <span className={styles.name}>{b.displayName}</span>
                  <span className={styles.meta}>
                    {b.approvedAt ? `Duyệt lúc ${formatTime(b.approvedAt)}` : 'Cấp trực tiếp'}
                  </span>
                </div>
                {admin && <RevokeForm userId={b.id} name={b.displayName} />}
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
