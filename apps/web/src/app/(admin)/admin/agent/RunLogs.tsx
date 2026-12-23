import type { AgentRunLogLine } from '@atp/shared';
import styles from '../admin.module.css';

const clock = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  fractionalSecondDigits: 3,
  hour12: false,
});

/** Giờ của dòng log (UTC từ api) theo giờ Việt Nam, tới mili giây. */
function lineTime(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : clock.format(d);
}

function fieldValue(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

/**
 * Các dòng log của một lượt (agent.md 4.10 `logs`), theo thứ tự ghi. Dòng ghi sau khi lượt đã lưu
 * (cảnh báo lưu trace, alert của SLO) chỉ có ở stdout của api, tìm bằng `run_id`.
 */
export function RunLogs({ logs, runId }: { logs: AgentRunLogLine[]; runId: string }) {
  if (logs.length === 0) {
    return (
      <p className={styles.meta}>
        Lượt này không lưu dòng log nào (lượt ghi trước khi có log, hoặc api không bật thu log).
      </p>
    );
  }
  return (
    <details className={styles.payload}>
      <summary>Log của lượt ({logs.length} dòng)</summary>
      <p className={styles.meta}>
        Trên stdout của api, mỗi dòng là một JSON có <code className={styles.code}>run_id</code>{' '}
        <code className={styles.code}>{runId}</code>.
      </p>
      <ol className={styles.logs} aria-label="Các dòng log của lượt">
        {logs.map((line, i) => (
          // Dòng log không có id; thứ tự ghi là cố định.
          <li key={`${line.time}-${String(i)}`} className={styles.logLine} data-level={line.level}>
            <span className={styles.logHead}>
              <time dateTime={line.time} className={styles.code}>
                {lineTime(line.time)}
              </time>
              <span className={styles.logLevel}>{line.level}</span>
              <span className={styles.code}>{line.target}</span>
            </span>
            <span className={styles.logMessage}>{line.message}</span>
            {Object.keys(line.fields).length > 0 && (
              <span className={styles.logFields}>
                {Object.entries(line.fields)
                  .map(([k, v]) => `${k}=${fieldValue(v)}`)
                  .join(' ')}
              </span>
            )}
          </li>
        ))}
      </ol>
    </details>
  );
}
