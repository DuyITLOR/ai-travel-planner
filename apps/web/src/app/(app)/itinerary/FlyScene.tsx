import styles from './itinerary.module.css';

/** Đám mây nét, gốc ở góc trái dưới, rộng khoảng 28 px. */
const CLOUD = 'M2 0a6 6 0 0 1 9-7a8 8 0 0 1 14 3a5 5 0 0 1 1 10H3a4 4 0 0 1-1-6z';

/** Mây của một ô 320 px; ô lặp hai lần và trôi sang trái đúng 320 px nên liền mạch. */
const FAR = [
  { x: 20, y: 34 },
  { x: 150, y: 22 },
  { x: 260, y: 40 },
];
const NEAR = [
  { x: 60, y: 118 },
  { x: 210, y: 112 },
];

function Clouds({ list, offset }: { list: { x: number; y: number }[]; offset: number }) {
  return (
    <g transform={`translate(${offset} 0)`}>
      {list.map((c) => (
        <path key={`${c.x}-${c.y}`} d={CLOUD} transform={`translate(${c.x} ${c.y})`} />
      ))}
    </g>
  );
}

/** Mây xa, trôi chậm sau máy bay. */
export function CloudsFarLayer() {
  return (
    <g className={styles.cloudsFar}>
      <Clouds list={FAR} offset={0} />
      <Clouds list={FAR} offset={320} />
    </g>
  );
}

/** Mây gần, trôi nhanh trước máy bay. */
export function CloudsNearLayer() {
  return (
    <g className={styles.cloudsNear}>
      <Clouds list={NEAR} offset={0} />
      <Clouds list={NEAR} offset={320} />
    </g>
  );
}

/** Máy bay chòng chành và vệt gió vụt qua phía sau. */
export function PlaneLayer() {
  return (
    <>
      <g className={styles.speed}>
        <path d="M56 52h26" />
        <path d="M40 52h4" />
        <path d="M66 112h22" />
        <path d="M50 112h4" />
        <path d="M48 82h14" />
      </g>

      <g className={styles.plane}>
        {/* Cánh xa, nằm sau thân. */}
        <path d="M152 76l-22-26h14l32 26" className={styles.bodyFill} />
        {/* Thân và đuôi đứng. */}
        <path
          d="M80 56h10q5 0 8 5l10 15h118c8 0 14 4 15 9c1 3-1 5-5 5H112c-6 0-9-2-12-7z"
          className={styles.bodyFill}
        />
        <path d="M80 56h10q5 0 8 5l4 6h-12z" className={styles.tail} />
        {/* Cửa sổ và buồng lái. */}
        <path d="M122 83h78" className={styles.windows} />
        <path d="M222 81h9" />
        {/* Cánh gần, nằm trước thân. */}
        <path d="M168 90l-28 28h14l40-28" className={styles.bodyFill} />
      </g>
    </>
  );
}
