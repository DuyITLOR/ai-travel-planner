import type { ScheduleReply } from '@atp/shared';
import Link from 'next/link';
import styles from './chat.module.css';

const money = new Intl.NumberFormat('vi-VN');
const vnd = (amount: number) => `${money.format(amount)}đ`;

/**
 * Xác nhận 2: lịch, món, chi phí và mọi vi phạm còn lại. Mọi số tiền lấy nguyên từ response,
 * web không tự tính. Chat không lưu lịch: Lưu (xác nhận 2, server kiểm tra lại) nằm ở bước 6 của
 * `/itinerary`, nên ở đây chỉ có link sang đó.
 */
export function ScheduleView({ plan }: { plan: ScheduleReply }) {
  const draft = !plan.complete || plan.violations.length > 0;
  // Chạm giới hạn (12 lần gọi tool, 90 giây, 2 vòng sửa) cũng là cảnh báo đỏ, kể cả khi lịch qua luật.
  const danger = draft || plan.limitReached;
  return (
    <section className={styles.panel} aria-labelledby="schedule-title">
      <h2 id="schedule-title" className={styles.panelTitle}>
        Lịch của bạn
      </h2>
      <p className={styles.summary}>{plan.text}</p>

      {danger && (
        <div role="alert" className={styles.danger}>
          <svg
            aria-hidden="true"
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            className={styles.dangerIcon}
          >
            <path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" />
            <path d="M12 9v4M12 17h.01" />
          </svg>
          <div className={styles.dangerBody}>
            <strong>
              {draft
                ? 'Lịch này chỉ là bản nháp: còn vi phạm, hãy kiểm tra trước khi đi.'
                : 'Agent đã chạm giới hạn: lịch qua mọi luật, nhưng hãy xem kỹ trước khi đi.'}
            </strong>
            {plan.violations.length > 0 && (
              <ul>
                {plan.violations.map((v, i) => (
                  <li key={`${v.rule}-${v.placeId ?? ''}-${i}`}>{v.message}</li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}
      {(plan.warnings.length > 0 || plan.ruleWarnings.length > 0) && (
        <ul className={styles.notes}>
          {plan.warnings.map((w) => (
            <li key={w}>{w}</li>
          ))}
          {/* Cảnh báo của bộ luật (rain-unchecked, ...): không chặn, hiện như ghi chú. */}
          {plan.ruleWarnings.map((w, i) => (
            <li key={`${w.rule}-${w.placeId ?? ''}-${i}`}>{w.message}</li>
          ))}
        </ul>
      )}
      {/* Gợi ý "Ngày đi hợp lý" (agent.md 4.5): lịch qua luật nhưng còn thiếu bữa, trống giờ, đi
          vòng... Không chặn, không đỏ; hiện nguyên câu của server. */}
      {plan.advice.length > 0 && (
        <div className={styles.advice}>
          <strong>Gợi ý để ngày đi trọn vẹn hơn</strong>
          <ul>
            {plan.advice.map((a, i) => (
              <li key={`${a.rule}-${a.placeId ?? ''}-${i}`}>{a.message}</li>
            ))}
          </ul>
        </div>
      )}

      {plan.stops.length === 0 ? (
        <p className={styles.summary}>Chưa có điểm nào trong lịch.</p>
      ) : (
        <ol className={styles.timeline}>
          {plan.stops.map((s, i) => (
            // Cùng một điểm có thể xuất hiện hai lần cùng giờ bắt đầu; vị trí làm khoá duy nhất.
            <li key={`${i}-${s.placeId}-${s.start}`} className={styles.stop}>
              {s.travelMinutesFromPrevious !== null && (
                <p className={styles.travel}>{s.travelMinutesFromPrevious} phút xe máy</p>
              )}
              <span className={styles.time}>
                {s.start}–{s.end}
              </span>
              <div className={styles.stopMain}>
                <div className={styles.stopHead}>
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
                        <span className={styles.price}>{vnd(it.unitPriceVnd)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </li>
          ))}
        </ol>
      )}

      <dl className={styles.totals}>
        <div>
          <dt>Mỗi người</dt>
          <dd className={styles.totalMain}>{vnd(plan.cost.perPersonVnd)}</dd>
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

      <p className={styles.badge}>
        Chat không lưu lịch. Để lưu vào nhóm, lập lịch ở <Link href="/itinerary">Lịch trình</Link>:
        bước 6 &ldquo;Xem lại và lưu&rdquo;.
      </p>
    </section>
  );
}
