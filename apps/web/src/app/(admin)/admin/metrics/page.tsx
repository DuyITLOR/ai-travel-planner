import {
  AGENT_METRICS_HOURS_DEFAULT,
  AGENT_METRICS_HOURS_MAX,
  type AgentAlert,
  type AgentMetrics,
} from '@atp/shared';
import Link from 'next/link';
import { fetchAgentAlerts, fetchAgentMetrics } from '@/lib/admin/api';
import { ADMIN_AGENT_PATH, ADMIN_METRICS_PATH } from '@/lib/auth/routes';
import styles from '../admin.module.css';
import { limitLabel, outcomeIsGood, outcomeLabel } from '../agent/TraceTimeline';
import { LOAD_FAILED, formatTime, load } from '../load';

/** Các cửa sổ có sẵn; `?hours=` khác (1–168) vẫn dùng được. */
const WINDOWS = [1, 6, 24, 72, AGENT_METRICS_HOURS_MAX] as const;

const number = new Intl.NumberFormat('vi-VN');
const decimal = new Intl.NumberFormat('vi-VN', { maximumFractionDigits: 1 });

function parseHours(value: unknown): number {
  if (typeof value !== 'string' || !/^\d{1,3}$/.test(value)) return AGENT_METRICS_HOURS_DEFAULT;
  const n = Number(value);
  return n >= 1 && n <= AGENT_METRICS_HOURS_MAX ? n : AGENT_METRICS_HOURS_DEFAULT;
}

function href(hours: number): string {
  return hours === AGENT_METRICS_HOURS_DEFAULT
    ? ADMIN_METRICS_PATH
    : `${ADMIN_METRICS_PATH}?hours=${String(hours)}`;
}

function windowLabel(hours: number): string {
  return hours % 24 === 0 ? `${String(hours / 24)} ngày` : `${String(hours)} giờ`;
}

function seconds(value: number | null): string {
  return value === null ? '—' : `${decimal.format(value)} s`;
}

/**
 * Micro-USD (số nguyên) thành đô la bằng cách chèn dấu thập phân vào chuỗi số, không qua số thực:
 * 196971 → US$0.1969.
 */
function formatMicroUsd(microUsd: number): string {
  const digits = String(microUsd).padStart(7, '0');
  return `US$${digits.slice(0, -6)}.${digits.slice(-6, -2)}`;
}

function share(part: number, whole: number): string {
  return whole === 0 ? '—' : `${decimal.format((part / whole) * 100)}%`;
}

type LimitStops = AgentMetrics['limitStops'];

/** `limitStops` theo mã `limitHit` của agent.md 4.10. */
const LIMIT_ROWS: ReadonlyArray<[string, (l: LimitStops) => number]> = [
  ['tool-calls', (l) => l.toolCalls],
  ['deadline', (l) => l.deadline],
  ['repairs', (l) => l.repairs],
  ['plan-spent', (l) => l.planSpent],
  ['server-schedule', (l) => l.serverSchedule],
];

type SearchParams = Promise<{ hours?: string | string[] }>;

/** Chỉ số các lượt Agent, SLO và lịch sử alert (docs/contract/admin.md 5.13, 5.14). */
export default async function AdminMetricsPage({ searchParams }: { searchParams: SearchParams }) {
  const raw = (await searchParams).hours;
  const hours = parseHours(typeof raw === 'string' ? raw : undefined);
  const [metrics, alerts] = await Promise.all([
    load('agent metrics', fetchAgentMetrics(hours)),
    load('agent alerts', fetchAgentAlerts()),
  ]);

  return (
    <section aria-labelledby="admin-metrics" className={styles.block}>
      <h2 id="admin-metrics" className={styles.blockTitle}>
        Chỉ số Agent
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
      {metrics ? (
        <Dashboard metrics={metrics} />
      ) : (
        <p role="alert" className={styles.empty}>
          {LOAD_FAILED}
        </p>
      )}
      <AlertHistory alerts={alerts?.alerts ?? null} />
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

function Dashboard({ metrics: m }: { metrics: AgentMetrics }) {
  const modelErrors = m.outcomes
    .filter((o) => o.outcome === 'agent-unavailable' || o.outcome === 'agent-failed')
    .reduce((sum, o) => sum + o.count, 0);
  const timeouts = m.outcomes.find((o) => o.outcome === 'timeout')?.count ?? 0;
  const busiest = Math.max(1, ...m.plansPerHour.map((p) => p.plans));
  const capUsed = Math.min(100, Math.floor((m.spend.monthMicroUsd / m.spend.capMicroUsd) * 100));

  return (
    <>
      <p className={styles.meta}>
        Từ <time dateTime={m.from}>{formatTime(m.from)}</time> đến{' '}
        <time dateTime={m.to}>{formatTime(m.to)}</time> (giờ Việt Nam).
      </p>

      <SloCard slo={m.slo} />

      <div className={styles.cards}>
        <Tile label="Lượt Agent" value={number.format(m.turns)} />
        <Tile
          label="Kế hoạch đã xếp lịch"
          value={number.format(m.plans)}
          hint="Kế hoạch có lượt xếp lịch trong cửa sổ"
        />
        <Tile
          label="Thời gian một kế hoạch"
          value={`${seconds(m.planSeconds.p50)} / ${seconds(m.planSeconds.p90)}`}
          hint="p50 / p90, tổng thời gian Agent chạy, không tính lúc người dùng chọn điểm"
        />
        <Tile
          label="Thời gian một lượt"
          value={`${seconds(m.turnSeconds.p50)} / ${seconds(m.turnSeconds.p90)}`}
          hint="p50 / p90"
        />
        <Tile
          label="Gọi tool đúng cấu trúc"
          value={share(m.toolCalls.wellFormed, m.toolCalls.total)}
          hint={`${number.format(m.toolCalls.wellFormed)} trên ${number.format(m.toolCalls.total)} lần gọi`}
        />
        <Tile
          label="Vòng sửa lịch"
          value={number.format(m.repairRounds.total)}
          hint={`${number.format(m.repairRounds.runsWithRepairs)} lượt có sửa`}
        />
        <Tile
          label="Vi phạm đã chặn"
          value={number.format(m.violationsBlocked.total)}
          hint="Mã luật của các bản lịch bị gửi lại để sửa"
        />
        <Tile
          label="Lỗi model, quá giờ"
          value={`${number.format(modelErrors)} / ${number.format(timeouts)}`}
          hint="Gateway lỗi hoặc không trả lời được / lượt bị cắt ở 120 giây"
        />
        <Tile
          label="Token"
          value={`${number.format(m.tokens.prompt)} / ${number.format(m.tokens.completion)}`}
          hint="Vào / ra"
        />
        <Tile
          label="Chi phí model"
          value={formatMicroUsd(m.spend.windowMicroUsd)}
          hint={`Tháng này ${formatMicroUsd(m.spend.monthMicroUsd)} trên mức ${formatMicroUsd(m.spend.capMicroUsd)} (${String(capUsed)}%)`}
        />
      </div>

      <h3 className={styles.subTitle}>Kế hoạch theo giờ</h3>
      {m.plansPerHour.length === 0 ? (
        <p className={styles.empty}>Chưa có kế hoạch nào được xếp lịch trong cửa sổ này.</p>
      ) : (
        <ol className={styles.bars} aria-label="Số kế hoạch mỗi giờ">
          {m.plansPerHour.map((p) => (
            <li key={p.hour} className={styles.barRow}>
              <time dateTime={p.hour} className={styles.barLabel}>
                {formatTime(p.hour)}
              </time>
              <span className={styles.barTrack} aria-hidden="true">
                <span
                  className={styles.barFill}
                  style={{ width: `${(p.plans / busiest) * 100}%` }}
                />
              </span>
              <span className={styles.barValue}>{number.format(p.plans)}</span>
            </li>
          ))}
        </ol>
      )}

      <h3 className={styles.subTitle}>Lượt dừng vì giới hạn</h3>
      <dl className={styles.facts}>
        {LIMIT_ROWS.map(([key, count]) => (
          <Fact key={key} label={limitLabel(key)} value={number.format(count(m.limitStops))} />
        ))}
      </dl>
      <p className={styles.meta}>
        Lượt bị cắt ở 120 giây của route là kết quả “Quá thời gian”, không phải một giới hạn.
      </p>

      <h3 className={styles.subTitle}>Kết quả các lượt</h3>
      {m.outcomes.length === 0 ? (
        <p className={styles.empty}>Chưa có lượt nào trong cửa sổ này.</p>
      ) : (
        <ul className={styles.chips}>
          {m.outcomes.map((o) => (
            <li
              key={o.outcome}
              className={`${styles.badge} ${outcomeIsGood(o.outcome) ? '' : styles.badgeWarn}`}
            >
              {outcomeLabel(o.outcome)}: {number.format(o.count)}
            </li>
          ))}
        </ul>
      )}

      <h3 className={styles.subTitle}>Vi phạm đã chặn theo luật</h3>
      {m.violationsBlocked.byRule.length === 0 ? (
        <p className={styles.empty}>Không bản lịch nào phải gửi lại để sửa.</p>
      ) : (
        <dl className={styles.facts}>
          {m.violationsBlocked.byRule.map((r) => (
            <Fact key={r.rule} label={r.rule} value={number.format(r.count)} />
          ))}
        </dl>
      )}
    </>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </>
  );
}

function SloCard({ slo }: { slo: AgentMetrics['slo'] }) {
  const judged = slo.withinPercent !== null;
  const status = !judged ? 'Chưa đủ lượt' : slo.breached ? 'Vi phạm' : 'Đạt';
  return (
    <article className={styles.item} aria-labelledby="slo-title">
      <header className={styles.itemHead}>
        <h3 id="slo-title" className={styles.name}>
          SLO: {slo.targetPercent}% lượt xong trong {slo.turnSeconds} giây
        </h3>
        <span
          className={`${styles.badge} ${!judged ? '' : slo.breached ? styles.badgeDanger : ''}`}
        >
          {status}
        </span>
      </header>
      <p className={styles.tileValue}>
        {slo.withinPercent === null ? '—' : `${decimal.format(slo.withinPercent)}%`}
      </p>
      <p className={styles.meta}>
        {number.format(slo.turnsInWindow)} lượt trong {slo.windowMinutes} phút gần nhất; chỉ xét khi
        có ít nhất {slo.minTurns} lượt. Mỗi lượt (đề xuất hay xếp lịch) được tính riêng; thời gian
        cả kế hoạch ở ô bên dưới. Alert được tính sau mỗi lượt.
      </p>
    </article>
  );
}

function AlertHistory({ alerts }: { alerts: AgentAlert[] | null }) {
  return (
    <>
      <h3 className={styles.subTitle}>Lịch sử alert</h3>
      {alerts === null ? (
        <p role="alert" className={styles.empty}>
          {LOAD_FAILED}
        </p>
      ) : alerts.length === 0 ? (
        <p className={styles.empty}>Alert chưa bắn lần nào.</p>
      ) : (
        <div className={styles.tableWrap}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th scope="col">Bắn lúc</th>
                <th scope="col">Đóng lúc</th>
                <th scope="col">Đạt</th>
                <th scope="col">Số lượt</th>
                <th scope="col">Lượt làm bắn</th>
                <th scope="col">Webhook</th>
              </tr>
            </thead>
            <tbody>
              {alerts.map((a) => (
                <tr key={a.id}>
                  <td>
                    <time dateTime={a.firedAt}>{formatTime(a.firedAt)}</time>
                  </td>
                  <td>
                    {a.resolvedAt === null ? (
                      <span className={`${styles.badge} ${styles.badgeDanger}`}>Đang mở</span>
                    ) : (
                      <time dateTime={a.resolvedAt}>{formatTime(a.resolvedAt)}</time>
                    )}
                  </td>
                  <td>
                    {decimal.format(a.valuePercent)}% (mục tiêu {a.targetPercent}%, {a.turnSeconds}{' '}
                    s)
                  </td>
                  <td>
                    {number.format(a.turnsInWindow)} / {a.windowMinutes} phút
                  </td>
                  <td>
                    <Link
                      href={`${ADMIN_AGENT_PATH}?id=${encodeURIComponent(a.runId)}`}
                      className={styles.code}
                    >
                      {a.runId}
                    </Link>
                  </td>
                  <td>{a.notified ? 'Đã gửi' : 'Chưa gửi'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
