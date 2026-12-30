import type { Journey } from '@atp/shared';
import { JourneyReplay } from '@/components/JourneyReplay';
import { distanceLabel, journeyKm, journeySketch, legColor } from '@/lib/notebook/journey';
import styles from './journeyCard.module.css';

const WIDTH = 560;
const HEIGHT = 220;

/**
 * Hành trình kèm bài đăng: hình thu nhỏ vẽ bằng SVG (bảng tin không phải nạp bản đồ cho từng bài)
 * và nút mở bản đồ phát lại.
 */
export function JourneyCard({ journey, author }: { journey: Journey; author: string }) {
  const { stops } = journey;
  const sketch = journeySketch(stops, WIDTH, HEIGHT, 28);
  return (
    <div className={styles.card}>
      <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} className={styles.sketch} aria-hidden="true">
        {sketch.legs.map((d, i) => (
          <path key={i} d={d} fill="none" stroke={legColor(i)} strokeWidth="2.5" />
        ))}
        {sketch.dots.map(([x, y], i) => (
          <circle key={i} cx={x} cy={y} r="4" className={styles.dot} />
        ))}
      </svg>
      <div className={styles.foot}>
        <div className={styles.text}>
          <strong>
            Hành trình {stops.length} nơi · {distanceLabel(journeyKm(stops))}
          </strong>
          <span className={styles.route}>
            {stops[0]?.name} → {stops.at(-1)?.name}
          </span>
        </div>
        <JourneyReplay stops={stops} traveller={author} />
      </div>
    </div>
  );
}
