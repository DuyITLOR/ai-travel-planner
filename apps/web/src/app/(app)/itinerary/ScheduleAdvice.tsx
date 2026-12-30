import type { RuleWarning } from '@atp/shared';
import styles from './itinerary.module.css';

/**
 * Gợi ý "Ngày đi hợp lý" của lịch Agent dựng (`advice`, docs/contract/agent.md mục 4.5): lịch qua
 * mọi luật nhưng còn thiếu bữa, trống giờ, ở một điểm quá lâu, đi vòng hoặc còn dư nhiều tiền.
 * Không phải vi phạm nên không đỏ và không chặn lưu. Hiện nguyên `message` (số phút, số tiền do
 * server tính) nên mã lạ cũng hiện được.
 */
export function ScheduleAdvice({ advice }: { advice: readonly RuleWarning[] }) {
  if (advice.length === 0) return null;
  return (
    <div className={styles.advice}>
      <strong>Gợi ý để ngày đi trọn vẹn hơn</strong>
      <ul>
        {advice.map((a, i) => (
          <li key={`${a.rule}-${a.placeId ?? ''}-${i}`}>{a.message}</li>
        ))}
      </ul>
    </div>
  );
}
