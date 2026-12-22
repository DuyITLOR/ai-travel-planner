import { type AdminReport, REPORT_STATUSES, type ReportStatus } from '@atp/shared';
import Link from 'next/link';
import { fetchAdminReports } from '@/lib/admin/api';
import { ADMIN_REPORTS_PATH } from '@/lib/auth/routes';
import { REPORT_REASON_LABEL } from '@/lib/companions/reasons';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, load } from '../load';
import { ReportReviewForm } from '../ReportReviewForm';
import { UnhideForm } from '../UnhideForm';

/** Tab "Điểm dừng": báo cáo điểm dừng trong lịch trình, làm ở việc khác (không có ở mục 5.8). */
const STOPS = 'stops';
type Tab = ReportStatus | typeof STOPS;
const TABS: readonly Tab[] = [...REPORT_STATUSES, STOPS];

const TAB_LABEL: Record<Tab, string> = {
  open: 'Chưa xử lý',
  resolved: 'Đã xử lý',
  dismissed: 'Bỏ qua',
  stops: 'Điểm dừng',
};

const EMPTY: Record<ReportStatus, string> = {
  open: 'Không có báo cáo nào chưa xử lý.',
  resolved: 'Chưa có báo cáo nào được xử lý.',
  dismissed: 'Chưa bỏ qua báo cáo nào.',
};

function parseTab(value: unknown): Tab {
  return TABS.find((t) => t === value) ?? 'open';
}

function href(tab: Tab): string {
  return tab === 'open' ? ADMIN_REPORTS_PATH : `${ADMIN_REPORTS_PATH}?status=${tab}`;
}

const REASONS: ReadonlyMap<string, string> = new Map(Object.entries(REPORT_REASON_LABEL));

/** Lý do web chưa biết (contract mục 6) thì hiện nguyên mã. */
function reasonLabel(reason: string): string {
  return REASONS.get(reason) ?? reason;
}

type SearchParams = Promise<{ status?: string }>;

/** Báo cáo người dùng (docs/contract/admin.md mục 5.8, 5.9, 5.10). */
export default async function AdminReportsPage({ searchParams }: { searchParams: SearchParams }) {
  const tab = parseTab((await searchParams).status);

  return (
    <section aria-labelledby="admin-reports" className={styles.block}>
      <h2 id="admin-reports" className={styles.blockTitle}>
        Báo cáo
      </h2>
      <nav aria-label="Loại báo cáo" className={styles.tabs}>
        {TABS.map((t) => (
          <Link
            key={t}
            href={href(t)}
            aria-current={t === tab ? 'page' : undefined}
            className={styles.tab}
          >
            {TAB_LABEL[t]}
          </Link>
        ))}
      </nav>
      {tab === STOPS ? (
        <p className={styles.empty}>
          Báo cáo điểm dừng trong lịch trình sẽ có ở bản sau. Hiện chưa có gì ở đây.
        </p>
      ) : (
        <ReportList status={tab} />
      )}
    </section>
  );
}

async function ReportList({ status }: { status: ReportStatus }) {
  const data = await load('reports', fetchAdminReports(status));
  if (!data) {
    return (
      <p role="alert" className={styles.empty}>
        {LOAD_FAILED}
      </p>
    );
  }
  if (data.reports.length === 0) return <p className={styles.empty}>{EMPTY[status]}</p>;
  return (
    <ul className={styles.list}>
      {data.reports.map((r) => (
        <li key={r.id}>
          <ReportItem report={r} />
        </li>
      ))}
    </ul>
  );
}

function ReportItem({ report }: { report: AdminReport }) {
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <span className={styles.name}>{report.reported.displayName}</span>
        <span className={styles.meta}>bị báo cáo bởi {report.reporter.displayName}</span>
        {report.reportedHidden && (
          <span className={`${styles.badge} ${styles.badgeDanger}`}>Đang ẩn khỏi gợi ý</span>
        )}
      </header>
      <dl className={styles.facts}>
        <dt>Lý do</dt>
        <dd>{reasonLabel(report.reason)}</dd>
        {report.detail && (
          <>
            <dt>Chi tiết</dt>
            <dd>{report.detail}</dd>
          </>
        )}
        <dt>Thời điểm</dt>
        <dd>
          <time dateTime={report.updatedAt}>{formatTime(report.updatedAt)}</time>
          {report.updatedAt !== report.createdAt &&
            ` (báo lần đầu ${formatTime(report.createdAt)})`}
        </dd>
        <dt>Báo cáo khác</dt>
        <dd>
          {report.otherReportCount > 0
            ? `${report.otherReportCount} báo cáo khác về người này`
            : 'Không có'}
        </dd>
      </dl>
      {report.status === 'open' ? (
        <ReportReviewForm reportId={report.id} alreadyHidden={report.reportedHidden} />
      ) : (
        <p className={styles.decision}>
          {report.status === 'resolved' ? 'Đã xử lý' : 'Đã bỏ qua'}
          {report.resolvedAt && ` lúc ${formatTime(report.resolvedAt)}`}
          {report.resolutionNote && `. Ghi chú: ${report.resolutionNote}`}
        </p>
      )}
      {report.reportedHidden && <UnhideForm userId={report.reported.id} />}
    </article>
  );
}
