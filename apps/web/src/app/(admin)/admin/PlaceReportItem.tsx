import type { AdminPlaceReport, AdminReport } from '@atp/shared';
import Link from 'next/link';
import { adminAgentConversationPath } from '@/lib/auth/routes';
import { PLACE_REPORT_REASON_LABEL } from '@/lib/places/reportReasons';
import styles from './admin.module.css';
import { formatTime } from './load';
import { PlaceReportReviewForm } from './PlaceReportReviewForm';
import { ReadOnlyNote } from './ReadOnlyNote';

// Lý do web chưa biết (contract mục 6) thì hiện nguyên mã.
const PLACE_REASONS: ReadonlyMap<string, string> = new Map(
  Object.entries(PLACE_REPORT_REASON_LABEL),
);

/** Báo cáo đã xử lý: quyết định, lúc nào và ghi chú. */
export function Decision({ report }: { report: AdminReport | AdminPlaceReport }) {
  return (
    <p className={styles.decision}>
      {report.status === 'resolved' ? 'Đã xử lý' : 'Đã bỏ qua'}
      {report.resolvedAt && ` lúc ${formatTime(report.resolvedAt)}`}
      {report.resolutionNote && `. Ghi chú: ${report.resolutionNote}`}
    </p>
  );
}

/**
 * Một báo cáo địa điểm (admin.md 5.0 AdminPlaceReport). Báo từ một lịch thì có lịch đó và lượt
 * Agent đã dựng lịch (4.3 "Báo từ một lịch", 5.14). `canReview` false (observer): không có nút xử lý.
 */
export function PlaceReportItem({
  report,
  canReview,
}: {
  report: AdminPlaceReport;
  canReview: boolean;
}) {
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
        {report.itineraryId && (
          <>
            <dt>Từ lịch trình</dt>
            <dd>
              <code className={styles.code}>{report.itineraryId}</code>
              {report.conversationId && (
                <>
                  {' · '}
                  <Link href={adminAgentConversationPath(report.conversationId)}>
                    Xem nhật ký Agent
                  </Link>
                </>
              )}
            </dd>
          </>
        )}
        <dt>Thời điểm</dt>
        <dd>
          <time dateTime={report.updatedAt}>{formatTime(report.updatedAt)}</time>
        </dd>
      </dl>
      {report.status !== 'open' ? (
        <Decision report={report} />
      ) : canReview ? (
        <PlaceReportReviewForm reportId={report.id} />
      ) : (
        <ReadOnlyNote />
      )}
    </article>
  );
}
