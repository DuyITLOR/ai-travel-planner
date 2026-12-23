import type { AgentStop } from '@atp/shared';
import Link from 'next/link';
import { PlaceReportDialog } from '@/components/PlaceReportDialog';
import styles from './itinerary.module.css';

const money = new Intl.NumberFormat('vi-VN');
export const vnd = (amount: number) => `${money.format(amount)}đ`;

type Stop = AgentStop & { note?: string | null };

/**
 * Lịch trong ngày: giờ, tên, món và tiền mỗi người của từng điểm (artboard W09). Dùng cho lịch
 * Agent vừa dựng và lịch đã lưu; mọi số tiền lấy nguyên từ response. `reportFrom`: id của lịch đã
 * lưu; có thì mỗi điểm có nút báo sai thông tin, gửi kèm lịch đó (admin.md 4.3 "Báo từ một lịch").
 */
export function ScheduleTimeline({ stops, reportFrom }: { stops: Stop[]; reportFrom?: string }) {
  if (stops.length === 0) return <p className={styles.help}>Chưa có điểm nào trong lịch.</p>;
  return (
    <ol className={styles.timeline}>
      {stops.map((s, i) => (
        // Một điểm có thể xuất hiện hai lần; vị trí làm khoá duy nhất.
        <li key={`${i}-${s.placeId}-${s.start}`} className={styles.stop}>
          {s.travelMinutesFromPrevious !== null && (
            <p className={styles.travel}>{s.travelMinutesFromPrevious} phút xe máy</p>
          )}
          <div className={styles.stopRow}>
            <span className={styles.stopTime}>
              <strong>{s.start}</strong>
              {s.end}
            </span>
            <span className={styles.stopNum} aria-hidden="true">
              {i + 1}
            </span>
            <div className={styles.stopMain}>
              <Link href={`/places/${s.placeId}`} className={styles.candName}>
                {s.name}
              </Link>
              {s.items.length > 0 && (
                <ul className={styles.items}>
                  {s.items.map((it) => (
                    <li key={it.itemId}>
                      {it.quantity} × {it.name} · {vnd(it.unitPriceVnd)}
                    </li>
                  ))}
                </ul>
              )}
              {s.note && <p className={styles.stopNote}>{s.note}</p>}
              {reportFrom && (
                <PlaceReportDialog
                  placeId={s.placeId}
                  placeName={s.name}
                  itineraryId={reportFrom}
                />
              )}
            </div>
            <span className={styles.stopCost}>
              <strong>{vnd(s.costPerPersonVnd)}</strong>
              mỗi người
            </span>
          </div>
        </li>
      ))}
    </ol>
  );
}

/** "Kế hoạch chi tiêu": tiền mỗi người so với trần chi, và tổng cả nhóm. */
export function CostPanel({
  cost,
  dayCount = 1,
}: {
  /** Số ngày của chuyến: hơn 1 thì số tiền là của cả chuyến. */
  dayCount?: number;
  cost: {
    perPersonVnd: number;
    people: number;
    totalVnd: number;
    budgetPerPersonVnd: number;
    /** Tổng của nhóm, khi yêu cầu có đặt (docs/contract/agent.md mục 3). */
    groupBudgetVnd?: number;
  };
}) {
  return (
    <section className={styles.panel} aria-labelledby="cost-title">
      <h2 id="cost-title" className={styles.panelTitle}>
        {dayCount > 1 ? `Chi tiêu cả chuyến ${dayCount} ngày` : 'Kế hoạch chi tiêu'}
      </h2>
      <div className={styles.costRow}>
        <label htmlFor="cost-each">Mỗi người</label>
        <span>
          <strong>{vnd(cost.perPersonVnd)}</strong> / {vnd(cost.budgetPerPersonVnd)}
        </span>
      </div>
      <progress
        id="cost-each"
        className={styles.meter}
        data-over={cost.perPersonVnd > cost.budgetPerPersonVnd ? '' : undefined}
        value={Math.min(cost.perPersonVnd, cost.budgetPerPersonVnd)}
        max={Math.max(cost.budgetPerPersonVnd, 1)}
      />
      <div className={styles.costRow}>
        <span>Cả nhóm {cost.people} người</span>
        <span>
          <strong>{vnd(cost.totalVnd)}</strong>
          {cost.groupBudgetVnd !== undefined && <> / {vnd(cost.groupBudgetVnd)}</>}
        </span>
      </div>
      <p className={styles.help}>
        Tiền do server tính từ vé và món đã chọn. Chưa gồm gửi xe, xăng hay Grab.
      </p>
    </section>
  );
}
