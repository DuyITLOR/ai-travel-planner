import { TRIP_MAX_MEMBERS } from '@atp/shared';
import styles from './trips.module.css';

/** Tám ô, tô số ô đã có người. Trang trí: số "2 / 8" luôn ghi bằng chữ ở cạnh. */
export function SeatMeter({ taken }: { taken: number }) {
  const seats = Array.from({ length: TRIP_MAX_MEMBERS }, (_, i) => i < taken);
  return (
    <span className={styles.seats} aria-hidden="true">
      {seats.map((on, i) => (
        // Tám ô cố định, không đổi thứ tự: vị trí chính là danh tính của ô.
        <span key={`seat-${String(i)}`} className={on ? styles.seatOn : styles.seat} />
      ))}
    </span>
  );
}
