import {
  AGENT_METRICS_HOURS_DEFAULT,
  AGENT_METRICS_HOURS_MAX,
  type PlanSessions,
} from '@atp/shared';
import Link from 'next/link';
import { fetchPlanSessions } from '@/lib/admin/api';
import {
  formatElapsed,
  formatMedian,
  formatRatio,
  modeLabel,
  parseSessionHours,
} from '@/lib/admin/sessions';
import { ADMIN_SESSIONS_PATH, adminAgentConversationPath, adminLogsPath } from '@/lib/auth/routes';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, load } from '../load';

/** Các cửa sổ có sẵn; `?hours=` khác (1–168) vẫn dùng được. */
const WINDOWS = [6, 24, 72, AGENT_METRICS_HOURS_MAX] as const;

const number = new Intl.NumberFormat('vi-VN');

function href(hours: number): string {
  return hours === AGENT_METRICS_HOURS_DEFAULT
    ? ADMIN_SESSIONS_PATH
    : `${ADMIN_SESSIONS_PATH}?hours=${String(hours)}`;
}

function windowLabel(hours: number): string {
  return hours % 24 === 0 ? `${String(hours / 24)} ngày` : `${String(hours)} giờ`;
}

type SearchParams = Promise<{ hours?: string | string[] }>;

/**
 * Phiên lập lịch (docs/contract/admin.md 5.17): mỗi lần người dùng mở màn tạo lịch tới lúc lưu,
 * thời gian, số lần sửa và số vi phạm đã chặn, để so lập với Agent và tự xếp.
 */
export default async function AdminSessionsPage({ searchParams }: { searchParams: SearchParams }) {
  const raw = (await searchParams).hours;
  const hours = parseSessionHours(typeof raw === 'string' ? raw : undefined);
  const data = await load('plan sessions', fetchPlanSessions(hours));

  return (
    <section aria-labelledby="admin-sessions" className={styles.block}>
      <h2 id="admin-sessions" className={styles.blockTitle}>
        Phiên lập lịch
      </h2>
      <nav aria-label="Cửa sổ thời gian" className={styles.tabs}>
        {WINDOWS.map((h) => (
          <Link
            key={h}
            href={href(h)}
            aria-current={h === hours ? 'page' : undefined}
            className={styles.tab}
          >
            {windowLabel(h)}
          </Link>
        ))}
      </nav>
      {data ? (
        <Sessions data={data} />
      ) : (
        <p role="alert" className={styles.empty}>
          {LOAD_FAILED}
        </p>
      )}
    </section>
  );
}

function Tile({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className={styles.tile}>
      <span className={styles.tileLabel}>{label}</span>
      <span className={styles.tileValue}>{value}</span>
      {hint && <span className={styles.countHint}>{hint}</span>}
    </div>
  );
}

function Sessions({ data }: { data: PlanSessions }) {
  const saved = data.sessions.filter((s) => s.savedAt !== null);
  const blocked = data.sessions.reduce(
    (sum, s) => sum + s.violationsBlocked + s.agentViolationsBlocked,
    0,
  );
  const ratio = formatRatio(data.agentToManual);

  return (
    <>
      <div className={styles.cards}>
        <Tile
          label="Phiên đã mở"
          value={number.format(data.sessions.length)}
          hint={`${number.format(saved.length)} phiên đã lưu lịch`}
        />
        <Tile
          label="Trung vị với Agent"
          value={formatMedian(data.medianSeconds.agent)}
          hint="Từ lúc mở yêu cầu tới lúc bấm Lưu"
        />
        <Tile
          label="Trung vị tự xếp"
          value={formatMedian(data.medianSeconds.manual)}
          hint="Từ lúc mở yêu cầu tới lúc bấm Lưu"
        />
        <Tile label="Agent so với tự xếp" value={ratio.value} hint={ratio.hint} />
        <Tile
          label="Vi phạm đã chặn"
          value={number.format(blocked)}
          hint="Lần lưu bị từ chối và vòng sửa của Agent"
        />
      </div>

      {data.sessions.length === 0 ? (
        <p className={styles.empty}>Chưa có phiên nào trong cửa sổ này.</p>
      ) : (
        <div className={styles.tableWrap}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th scope="col">Mở lúc</th>
                <th scope="col">Người dùng</th>
                <th scope="col">Cách lập</th>
                <th scope="col">Thời gian</th>
                <th scope="col">Lần sửa</th>
                <th scope="col">Kiểm tra có vi phạm</th>
                <th scope="col">Vi phạm đã chặn</th>
                <th scope="col">Nhật ký</th>
              </tr>
            </thead>
            <tbody>
              {data.sessions.map((s) => (
                <tr key={s.id}>
                  <td>{formatTime(s.openedAt)}</td>
                  <td>{s.userName ?? 'Chưa đặt tên'}</td>
                  <td>
                    <span className={styles.badge}>{modeLabel(s.mode)}</span>
                  </td>
                  <td>{formatElapsed(s.elapsedMs)}</td>
                  <td>{s.edits === null ? '—' : number.format(s.edits)}</td>
                  <td>
                    {number.format(s.checksWithViolations)} lần · {number.format(s.violationsSeen)}{' '}
                    vi phạm
                  </td>
                  <td>
                    {number.format(s.violationsBlocked)} khi lưu ·{' '}
                    {number.format(s.agentViolationsBlocked)} của Agent
                  </td>
                  <td>
                    <Link href={adminLogsPath(s.id)}>Log của phiên</Link>
                    {s.conversationId && (
                      <>
                        {' · '}
                        <Link href={adminAgentConversationPath(s.conversationId)}>
                          Xem lượt Agent
                        </Link>
                      </>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
