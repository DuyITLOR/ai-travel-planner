import type { AdminAgentMessage, AgentRun } from '@atp/shared';
import Link from 'next/link';
import { notFound } from 'next/navigation';
import { ApiProblem, fetchAgentConversation, fetchConversationPlaceReports } from '@/lib/admin/api';
import { ADMIN_AGENT_PATH, adminLogsPath } from '@/lib/auth/routes';
import styles from '../../admin.module.css';
import { LOAD_FAILED, formatTime, isAdminCaller, load } from '../../load';
import { PlaceReportItem } from '../../PlaceReportItem';
import { RunLogs } from '../RunLogs';
import { TraceTimeline, formatMs, limitLabel, outcomeIsGood, outcomeLabel } from '../TraceTimeline';

const number = new Intl.NumberFormat('vi-VN');

const TURN_LABEL: Record<AgentRun['turn'], string> = {
  suggest: 'Đề xuất điểm (4.1)',
  schedule: 'Xếp lịch (4.2)',
};

type Params = Promise<{ conversationId: string }>;

/**
 * Một cuộc chat Agent: các tin và trace từng lượt (docs/contract/admin.md 5.14). Báo cáo địa điểm (5.11) chỉ
 * admin đọc được, nên observer không thấy mục đó.
 */
export default async function AdminAgentConversationPage({ params }: { params: Params }) {
  const { conversationId } = await params;
  const admin = await isAdminCaller();
  const [data, reports] = await Promise.all([
    load(
      'agent conversation',
      fetchAgentConversation(conversationId).catch((e: unknown) => {
        if (e instanceof ApiProblem && e.slug === 'conversation-not-found') notFound();
        throw e;
      }),
    ),
    admin
      ? load('conversation place reports', fetchConversationPlaceReports(conversationId))
      : null,
  ]);

  return (
    <section aria-labelledby="admin-agent-conversation" className={styles.block}>
      <Link href={ADMIN_AGENT_PATH} className={styles.meta}>
        ← Nhật ký Agent
      </Link>
      {!data ? (
        <p role="alert" className={styles.empty}>
          {LOAD_FAILED}
        </p>
      ) : (
        <>
          <h2 id="admin-agent-conversation" className={styles.blockTitle}>
            {data.title}
          </h2>
          <dl className={styles.facts}>
            <dt>Người dùng</dt>
            <dd>
              {data.ownerName ?? 'Chưa có tên'} <code className={styles.code}>{data.userId}</code>
            </dd>
            <dt>Mã cuộc</dt>
            <dd>
              <code className={styles.code}>{data.id}</code>{' '}
              <Link href={adminLogsPath(data.id)}>Mọi log có id này</Link>
            </dd>
            <dt>Thời điểm</dt>
            <dd>
              Tạo {formatTime(data.createdAt)}, cập nhật{' '}
              <time dateTime={data.updatedAt}>{formatTime(data.updatedAt)}</time>
            </dd>
          </dl>

          <h3 className={styles.subTitle}>Các lượt ({data.runs.length})</h3>
          {data.runs.length === 0 ? (
            <p className={styles.empty}>
              Cuộc này chưa có lượt nào được ghi trace (lượt chạy trước khi có trace không được
              ghi).
            </p>
          ) : (
            <ol className={styles.list}>
              {data.runs.map((r) => (
                <li key={r.runId} id={`run-${r.runId}`} className={styles.anchor}>
                  <RunItem run={r} />
                </li>
              ))}
            </ol>
          )}

          {admin && (
            <>
              <h3 className={styles.subTitle}>
                Báo cáo từ lịch này{reports ? ` (${reports.reports.length})` : ''}
              </h3>
              {!reports ? (
                <p role="alert" className={styles.empty}>
                  {LOAD_FAILED}
                </p>
              ) : reports.reports.length === 0 ? (
                <p className={styles.empty}>
                  Chưa ai báo sai thông tin một điểm của lịch mà cuộc này đã dựng.
                </p>
              ) : (
                <ul className={styles.list}>
                  {reports.reports.map((r) => (
                    <li key={r.id}>
                      <PlaceReportItem report={r} />
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}

          <h3 className={styles.subTitle}>Các tin ({data.messages.length})</h3>
          {data.messages.length === 0 ? (
            <p className={styles.empty}>Cuộc này chưa có tin nào.</p>
          ) : (
            <ol className={styles.list}>
              {data.messages.map((m) => (
                <li key={m.id}>
                  <MessageItem message={m} />
                </li>
              ))}
            </ol>
          )}
        </>
      )}
    </section>
  );
}

function RunItem({ run }: { run: AgentRun }) {
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <span className={styles.name}>{TURN_LABEL[run.turn]}</span>
        <span className={`${styles.badge} ${outcomeIsGood(run.outcome) ? '' : styles.badgeWarn}`}>
          {outcomeLabel(run.outcome)}
        </span>
        {run.limitHit !== null && (
          <span className={`${styles.badge} ${styles.badgeDanger}`}>Chạm giới hạn</span>
        )}
        <span className={styles.meta}>
          <time dateTime={run.startedAt}>{formatTime(run.startedAt)}</time> ·{' '}
          {formatMs(run.elapsedMs)}
        </span>
      </header>
      <dl className={styles.facts}>
        <dt>Mã lượt (run_id)</dt>
        <dd>
          <code className={styles.code}>{run.runId}</code>
        </dd>
        <dt>Kế hoạch</dt>
        <dd>
          {run.planSeq === null ? 'Không ghi (lượt cũ)' : `Kế hoạch thứ ${String(run.planSeq + 1)}`}
        </dd>
        <dt>Giới hạn</dt>
        <dd>{run.limitHit === null ? 'Không chạm' : limitLabel(run.limitHit)}</dd>
        <dt>Tin kết thúc lượt</dt>
        <dd>{run.messageId === null ? 'Không lưu được' : `#${run.messageId}`}</dd>
        <dt>Model</dt>
        <dd>{run.model ?? 'Chưa cấu hình'}</dd>
        <dt>Số lần</dt>
        <dd>
          {run.modelCalls} lần gọi model, {run.toolCalls} lần gọi tool, {run.repairRounds} vòng sửa
        </dd>
        <dt>Token</dt>
        <dd>
          Vào {number.format(run.promptTokens)}, ra {number.format(run.completionTokens)}
        </dd>
      </dl>
      <TraceTimeline run={run} />
      <RunLogs logs={run.logs} runId={run.runId} />
    </article>
  );
}

const ROLE_LABEL: ReadonlyMap<string, string> = new Map([
  ['user', 'Người dùng'],
  ['assistant', 'Agent'],
]);

function MessageItem({ message: m }: { message: AdminAgentMessage }) {
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <span className={styles.name}>{ROLE_LABEL.get(m.role) ?? m.role}</span>
        <span className={styles.badge}>{m.kind}</span>
        <span className={styles.meta}>
          #{m.id} · <time dateTime={m.createdAt}>{formatTime(m.createdAt)}</time>
          {m.contextTokens !== null && ` · ${number.format(m.contextTokens)} token ngữ cảnh`}
        </span>
      </header>
      <p className={styles.body}>{m.text}</p>
      {m.payload !== null && m.payload !== undefined && (
        <details className={styles.payload}>
          <summary>Payload</summary>
          <pre>{JSON.stringify(m.payload, null, 2)}</pre>
        </details>
      )}
    </article>
  );
}
