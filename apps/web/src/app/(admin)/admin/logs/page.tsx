import { ADMIN_LOGS_BY_ID_MAX, ADMIN_LOGS_LATEST_MAX, type AdminLogLine } from '@atp/shared';
import Link from 'next/link';
import { fetchAdminLogs } from '@/lib/admin/api';
import { fieldText, parseLogSearch } from '@/lib/admin/logs';
import {
  ADMIN_AGENT_PATH,
  ADMIN_LOGS_PATH,
  adminAgentConversationPath,
  adminLogsPath,
} from '@/lib/auth/routes';
import styles from '../admin.module.css';
import { LOAD_FAILED, load } from '../load';

const clock = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  fractionalSecondDigits: 3,
  hour12: false,
});

/** Giờ của dòng (UTC từ api) theo giờ Việt Nam, tới mili giây. */
function lineTime(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : clock.format(d);
}

type SearchParams = Promise<{ id?: string | string[]; level?: string | string[] }>;

/**
 * Dòng log của api (docs/contract/admin.md 5.18): mọi dòng nhắc tới một id (lượt, cuộc chat, phiên
 * lập lịch, lịch, alert, báo cáo), dòng mới trước, giữ 14 ngày. Không có id thì các dòng mới nhất.
 */
export default async function AdminLogsPage({ searchParams }: { searchParams: SearchParams }) {
  const params = await searchParams;
  const { search, query, invalid } = parseLogSearch(params);

  return (
    <section aria-labelledby="admin-logs" className={styles.block}>
      <h2 id="admin-logs" className={styles.blockTitle}>
        Log hệ thống
      </h2>
      <p className={styles.meta}>
        Mọi dòng log của api (mức INFO trở lên) được giữ 14 ngày. Dán một mã bất kỳ: mã lượt chạy,
        cuộc chat, phiên lập lịch, lịch trình, alert hay báo cáo. Log không chứa tên, email hay chữ
        người dùng gõ.
      </p>
      <form method="get" action={ADMIN_LOGS_PATH} role="search" className={styles.search}>
        <label className={styles.field}>
          Mã cần tìm
          <input
            name="id"
            defaultValue={query}
            className={styles.input}
            placeholder="vd. 0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650"
            autoComplete="off"
            spellCheck={false}
            aria-invalid={invalid || undefined}
            aria-describedby={invalid ? 'logs-id-error' : undefined}
          />
        </label>
        <label className={styles.field}>
          Mức
          <select name="level" defaultValue={search.level ?? ''} className={styles.input}>
            <option value="">Mọi mức</option>
            <option value="WARN">WARN và ERROR</option>
            <option value="ERROR">Chỉ ERROR</option>
          </select>
        </label>
        <div className={styles.actions}>
          <button type="submit" className={`${styles.button} ${styles.primary}`}>
            Tìm
          </button>
          {(query !== '' || search.level) && (
            <Link href={ADMIN_LOGS_PATH} className={styles.button}>
              Dòng mới nhất
            </Link>
          )}
        </div>
        {invalid && (
          <p id="logs-id-error" role="alert" className={styles.error}>
            Mã phải là UUID 36 ký tự có gạch nối.
          </p>
        )}
      </form>
      {!invalid && <Lines id={search.id} level={search.level} />}
    </section>
  );
}

async function Lines({ id, level }: Parameters<typeof fetchAdminLogs>[0]) {
  const data = await load('api logs', fetchAdminLogs({ id, level }));
  if (!data) {
    return (
      <p role="alert" className={styles.empty}>
        {LOAD_FAILED}
      </p>
    );
  }
  if (data.lines.length === 0) {
    return (
      <p className={styles.empty}>
        {id
          ? 'Không có dòng log nào nhắc tới mã này trong 7 ngày qua.'
          : 'Chưa có dòng log nào trong 7 ngày qua.'}
      </p>
    );
  }
  const max = id ? ADMIN_LOGS_BY_ID_MAX : ADMIN_LOGS_LATEST_MAX;
  return (
    <>
      <p className={styles.meta}>
        {data.lines.length} dòng, mới trước
        {data.lines.length >= max ? ` (chỉ hiện ${String(max)} dòng mới nhất)` : ''}.
      </p>
      <ol className={styles.logs} aria-label="Các dòng log">
        {data.lines.map((line, i) => (
          // Dòng log không có id; thứ tự của api là cố định.
          <LogLine key={`${line.time}-${String(i)}`} line={line} current={id} />
        ))}
      </ol>
    </>
  );
}

function LogLine({ line, current }: { line: AdminLogLine; current: string | undefined }) {
  const fields = Object.entries(line.fields);
  return (
    <li className={styles.logLine} data-level={line.level}>
      <span className={styles.logHead}>
        <time dateTime={line.time} className={styles.code}>
          {lineTime(line.time)}
        </time>
        <span className={styles.logLevel}>{line.level}</span>
        <span className={styles.code}>{line.target}</span>
      </span>
      <span className={styles.logMessage}>{line.message}</span>
      {fields.length > 0 && (
        <span className={styles.logFields}>
          {fields.map(([k, v]) => `${k}=${fieldText(v)}`).join(' ')}
        </span>
      )}
      {(line.runId || line.conversationId) && (
        <span className={styles.logFields}>
          {line.runId && (
            <Link
              href={`${ADMIN_AGENT_PATH}?id=${encodeURIComponent(line.runId)}`}
              className={styles.logLink}
            >
              Lượt Agent {line.turn ?? ''}
            </Link>
          )}{' '}
          {line.conversationId && (
            <Link href={adminAgentConversationPath(line.conversationId)} className={styles.logLink}>
              Trace của cuộc chat
            </Link>
          )}
        </span>
      )}
      {line.ids.some((x) => x !== current) && (
        <span className={styles.logFields}>
          Tìm theo mã khác:{' '}
          {line.ids
            .filter((x) => x !== current)
            .map((x) => (
              <Link key={x} href={adminLogsPath(x)} className={styles.logLink}>
                {x}
              </Link>
            ))}
        </span>
      )}
    </li>
  );
}
