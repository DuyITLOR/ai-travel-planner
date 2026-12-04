import type { ScheduleReply } from '@atp/shared';
import Link from 'next/link';
import styles from './chat.module.css';

const money = new Intl.NumberFormat('vi-VN');
const vnd = (amount: number) => `${money.format(amount)}đ`;

/**
 * Xác nhận 2: lịch, món, chi phí và mọi vi phạm còn lại. Mọi số tiền lấy nguyên từ response,
 * web không tự tính. Chưa có nút Lưu thật (lát mỏng F5).
 */
export function ScheduleView({ plan }: { plan: ScheduleReply }) {
  const draft = !plan.complete || plan.violations.length > 0;
  return (
    <section className={styles.panel} aria-labelledby="schedule-title">
      <h2 id="schedule-title" className={styles.panelTitle}>
        Lịch của bạn
      </h2>
      <p className={styles.summary}>{plan.text}</p>

      {draft && (
        <div role="alert" className={styles.danger}>
          <strong>Lịch này chỉ là bản nháp: còn vi phạm, hãy kiểm tra trước khi đi.</strong>
          {plan.violations.length > 0 && (
            <ul>
              {plan.violations.map((v, i) => (
                <li key={`${v.rule}-${v.placeId ?? ''}-${i}`}>{v.message}</li>
              ))}
            </ul>
          )}
        </div>
      )}
      {plan.warnings.length > 0 && (
        <ul className={styles.notes}>
          {plan.warnings.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
      )}

      {plan.stops.length === 0 ? (
        <p className={styles.hint}>Chưa có điểm nào trong lịch.</p>
      ) : (
        <ol className={styles.timeline}>
          {plan.stops.map((s, i) => (
            // Cùng một điểm có thể xuất hiện hai lần cùng giờ bắt đầu; vị trí làm khoá duy nhất.
            <li key={`${i}-${s.placeId}-${s.start}`} className={styles.stop}>
              {s.travelMinutesFromPrevious !== null && (
                <p className={styles.travel}>{s.travelMinutesFromPrevious} phút xe máy</p>
              )}
              <div className={styles.stopHead}>
                <span className={styles.time}>
                  {s.start}–{s.end}
                </span>
                <Link href={`/places/${s.placeId}`} className={styles.cardName}>
                  {s.name}
                </Link>
                <span className={styles.stopCost}>{vnd(s.costPerPersonVnd)}/người</span>
              </div>
              {s.items.length > 0 && (
                <ul className={styles.items}>
                  {s.items.map((it) => (
                    <li key={it.itemId}>
                      <span>
                        {it.quantity} × {it.name}
                      </span>
                      <span>{vnd(it.unitPriceVnd)}</span>
                    </li>
                  ))}
                </ul>
              )}
            </li>
          ))}
        </ol>
      )}

      <dl className={styles.totals}>
        <div>
          <dt>Mỗi người</dt>
          <dd>{vnd(plan.cost.perPersonVnd)}</dd>
        </div>
        <div>
          <dt>Mức chi mỗi người</dt>
          <dd>{vnd(plan.cost.budgetPerPersonVnd)}</dd>
        </div>
        <div>
          <dt>Cả nhóm ({plan.cost.people} người)</dt>
          <dd>{vnd(plan.cost.totalVnd)}</dd>
        </div>
      </dl>

      <div className={styles.saveRow}>
        <button type="button" className={styles.confirm} disabled aria-describedby="save-soon">
          Lưu
        </button>
        <span id="save-soon" className={styles.summary}>
          Sắp có
        </span>
      </div>
    </section>
  );
}
