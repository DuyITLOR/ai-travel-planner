import type { AgentContext } from '@atp/shared';
import { contextLabel, contextPercent } from '@/lib/agent/context';
import styles from './chat.module.css';

const RADIUS = 10.5;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
const WARNING_AT = 75;
const DANGER_AT = 90;

/**
 * Vòng cho biết hội thoại đã dùng bao nhiêu cửa sổ ngữ cảnh của model (docs/contract/agent.md 4.1).
 * Con số luôn hiện, đổi màu từ mức cảnh báo.
 */
export function ContextMeter({ context }: { context: AgentContext }) {
  const percent = contextPercent(context);
  const label = contextLabel(context);
  if (percent === null || label === null) return null;

  const text = `Ngữ cảnh: ${label}`;
  const level =
    percent >= DANGER_AT ? styles.meterDanger : percent >= WARNING_AT ? styles.meterWarning : '';

  return (
    <div role="img" aria-label={text} title={text} className={`${styles.meter} ${level}`}>
      <svg viewBox="0 0 24 24" className={styles.meterRing} aria-hidden="true">
        <circle cx="12" cy="12" r={RADIUS} className={styles.meterTrack} />
        <circle
          cx="12"
          cy="12"
          r={RADIUS}
          className={styles.meterValue}
          strokeDasharray={CIRCUMFERENCE}
          strokeDashoffset={CIRCUMFERENCE * (1 - percent / 100)}
          transform="rotate(-90 12 12)"
        />
      </svg>
      {/* Always shown: a nearly empty ring alone reads as a loading spinner. */}
      <span className={styles.meterNumber} aria-hidden="true">
        {percent}%
      </span>
    </div>
  );
}
