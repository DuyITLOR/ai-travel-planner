import {
  type AdminPlaceReport,
  type AdminReport,
  REPORT_STATUSES,
  type ReportStatus,
} from '@atp/shared';
import Link from 'next/link';
import { fetchAdminPlaceReports, fetchAdminReports } from '@/lib/admin/api';
import { ADMIN_REPORTS_PATH } from '@/lib/auth/routes';
import { REPORT_REASON_LABEL } from '@/lib/companions/reasons';
import { PLACE_REPORT_REASON_LABEL } from '@/lib/places/reportReasons';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, load } from '../load';
import { PlaceReportReviewForm } from '../PlaceReportReviewForm';
import { ReportReviewForm } from '../ReportReviewForm';
import { UnhideForm } from '../UnhideForm';

/** Báo cáo người dùng (mục 5.8) hay báo cáo địa điểm (mục 5.11). */
const KINDS = ['users', 'places'] as const;
type Kind = (typeof KINDS)[number];

const KIND_LABEL: Record<Kind, string> = { users: 'Người dùng', places: 'Địa điểm' };

const STATUS_LABEL: Record<ReportStatus, string> = {
  open: 'Chưa xử lý',
  resolved: 'Đã xử lý',
  dismissed: 'Bỏ qua',
};

const EMPTY: Record<ReportStatus, string> = {
  open: 'Không có báo cáo nào chưa xử lý.',
  resolved: 'Chưa có báo cáo nào được xử lý.',
  dismissed: 'Chưa bỏ qua báo cáo nào.',
};

function href(kind: Kind, status: ReportStatus): string {
  const q = new URLSearchParams();
  if (kind !== 'users') q.set('kind', kind);
  if (status !== 'open') q.set('status', status);
  const query = q.toString();
  return query ? `${ADMIN_REPORTS_PATH}?${query}` : ADMIN_REPORTS_PATH;
}

// Lý do web chưa biết (contract mục 6) thì hiện nguyên mã.
const REASONS: ReadonlyMap<string, string> = new Map(Object.entries(REPORT_REASON_LABEL));
const PLACE_REASONS: ReadonlyMap<string, string> = new Map(
  Object.entries(PLACE_REPORT_REASON_LABEL),
);

type SearchParams = Promise<{ kind?: string; status?: string }>;

/** Báo cáo người dùng (docs/contract/admin.md mục 5.8–5.10) và địa điểm (mục 5.11, 5.12). */
export default async function AdminReportsPage({ searchParams }: { searchParams: SearchParams }) {
  const params = await searchParams;
  const kind = KINDS.find((k) => k === params.kind) ?? 'users';
  const status = REPORT_STATUSES.find((s) => s === params.status) ?? 'open';

  return (
    <section aria-labelledby="admin-reports" className={styles.block}>
      <h2 id="admin-reports" className={styles.blockTitle}>
        Báo cáo
      </h2>
      <nav aria-label="Loại báo cáo" className={styles.tabs}>
        {KINDS.map((k) => (
          <Link
            key={k}
            href={href(k, 'open')}
            aria-current={k === kind ? 'page' : undefined}
            className={styles.tab}
          >
            {KIND_LABEL[k]}
          </Link>
        ))}
      </nav>
      <nav aria-label="Trạng thái báo cáo" className={styles.tabs}>
        {REPORT_STATUSES.map((s) => (
          <Link
            key={s}
            href={href(kind, s)}
            aria-current={s === status ? 'page' : undefined}
            className={styles.tab}
          >
            {STATUS_LABEL[s]}
          </Link>
        ))}
      </nav>
      {kind === 'places' ? <PlaceReportList status={status} /> : <ReportList status={status} />}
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
          <span className={`${styles.badge} ${styles.badgeDanger}`}>
            Đang ẩn khỏi gợi ý và tìm kiếm
          </span>
        )}
      </header>
      <dl className={styles.facts}>
        <dt>Lý do</dt>
        <dd>{REASONS.get(report.reason) ?? report.reason}</dd>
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
        <Decision report={report} />
      )}
      {report.reportedHidden && <UnhideForm userId={report.reported.id} />}
    </article>
  );
}

function Decision({ report }: { report: AdminReport | AdminPlaceReport }) {
  return (
    <p className={styles.decision}>
      {report.status === 'resolved' ? 'Đã xử lý' : 'Đã bỏ qua'}
      {report.resolvedAt && ` lúc ${formatTime(report.resolvedAt)}`}
      {report.resolutionNote && `. Ghi chú: ${report.resolutionNote}`}
    </p>
  );
}

async function PlaceReportList({ status }: { status: ReportStatus }) {
  const data = await load('place reports', fetchAdminPlaceReports(status));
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
          <PlaceReportItem report={r} />
        </li>
      ))}
    </ul>
  );
}

function PlaceReportItem({ report }: { report: AdminPlaceReport }) {
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <Link href={`/places/${encodeURIComponent(report.place.id)}`} className={styles.name}>
          {report.place.name}
        </Link>
        <span className={styles.meta}>
          mã {report.place.id} · báo bởi {report.reporter.displayName}
        </span>
      </header>
      <dl className={styles.facts}>
        <dt>Thông tin sai</dt>
        <dd>{PLACE_REASONS.get(report.reason) ?? report.reason}</dd>
        {report.detail && (
          <>
            <dt>Ghi chú</dt>
            <dd>{report.detail}</dd>
          </>
        )}
        <dt>Thời điểm</dt>
        <dd>
          <time dateTime={report.updatedAt}>{formatTime(report.updatedAt)}</time>
        </dd>
      </dl>
      {report.status === 'open' ? (
        <PlaceReportReviewForm reportId={report.id} />
      ) : (
        <Decision report={report} />
      )}
    </article>
  );
}
