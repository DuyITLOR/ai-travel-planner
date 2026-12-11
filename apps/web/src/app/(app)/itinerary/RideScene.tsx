import type { ReactNode } from 'react';
import styles from './itinerary.module.css';

/**
 * Nhà cửa của một ô 320 px, vẽ nét như phố Sài Gòn: nhà ống, toà tháp búp sen, toà cao bậc thang.
 * Ô lặp hai lần và trôi sang trái đúng 320 px nên vòng lặp liền mạch.
 */
const SKYLINE = [
  'M4 128V100h16v-8h14v36',
  'M40 128V72h14v-8h12v64',
  'M72 128V98h22v30',
  // Tháp búp sen, có sân đỗ trực thăng.
  'M104 128l3-82q7-14 14 0l3 82',
  'M106 62h16',
  'M132 128V80h20v48',
  // Toà cao bậc thang.
  'M160 128V34h8v-10h6v-8h4v8h6v10h8v94',
  'M200 128V92h12v-6h12v42',
  'M232 128V60h22v68',
  'M262 128V104h18v-6h10v30',
  'M296 128V76h18v52',
];

/** Cây ven đường của lớp gần, trôi nhanh hơn nhà để có chiều sâu. */
const TREES = [
  { x: 30, r: 9 },
  { x: 140, r: 11 },
  { x: 250, r: 8 },
];

function Skyline({ offset }: { offset: number }) {
  return (
    <g transform={`translate(${offset} 0)`}>
      {SKYLINE.map((d) => (
        <path key={d} d={d} />
      ))}
    </g>
  );
}

function Trees({ offset }: { offset: number }) {
  return (
    <g transform={`translate(${offset} 0)`}>
      {TREES.map((t) => (
        <g key={t.x}>
          <path d={`M${t.x} 128v-${t.r + 6}`} />
          <circle cx={t.x} cy={128 - t.r - 10} r={t.r} />
        </g>
      ))}
    </g>
  );
}

function Wheel({ cx }: { cx: number }) {
  return (
    <g className={styles.wheel} style={{ transformOrigin: `${cx}px 118px` }}>
      <circle cx={cx} cy={118} r={9} className={styles.tyre} />
      <path d={`M${cx - 5} 118h10M${cx} 113v10`} />
    </g>
  );
}

/** Khung SVG chung của các cảnh 320×140 (xe hơi, máy bay, hành trình). Thuần trang trí. */
export function SceneFrame({ children }: { children: ReactNode }) {
  return (
    <svg
      className={styles.scene}
      viewBox="0 0 320 140"
      aria-hidden="true"
      focusable="false"
      fill="none"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {children}
    </svg>
  );
}

/** Cảnh xe hơi chạy qua phố, cho màn chờ Agent dựng lịch. */
export function RideScene() {
  return (
    <SceneFrame>
      <StreetLayer />
      <CarLayer />
    </SceneFrame>
  );
}

/** Phố: nhà trôi chậm, cây trôi nhanh, mặt đường và vạch kẻ chạy. */
export function StreetLayer() {
  return (
    <>
      <g className={styles.skyline}>
        <Skyline offset={0} />
        <Skyline offset={320} />
      </g>
      <g className={styles.trees}>
        <Trees offset={0} />
        <Trees offset={320} />
      </g>

      <path d="M0 128.5h320" className={styles.ground} />
      <path d="M0 134.5h640" className={styles.lane} />
    </>
  );
}

/** Xe hơi: thân xe nhún, bánh quay, khói phụt từ ống xả phía sau. */
export function CarLayer() {
  return (
    <>
      <g className={styles.puffs}>
        <circle cx={90} cy={114} r={3.5} />
        <circle cx={90} cy={114} r={3.5} />
        <circle cx={90} cy={114} r={3.5} />
      </g>

      <g className={styles.car}>
        <g className={styles.carBody}>
          {/* Thân xe, khoét hai hốc bánh. */}
          <path
            d="M92 118V104q0-6 6-7l16-2l16-15q3-3 8-3h30q5 0 8 3l14 15l14 3q8 2 8 10v8q0 2-2 2h-20a12 12 0 0 0-24 0h-38a12 12 0 0 0-24 0z"
            className={styles.bodyFill}
          />
          {/* Cửa kính sau và trước. */}
          <path d="M120 94l13-12q2-2 5-2h12v14z" className={styles.glass} />
          <path d="M156 80h12q4 0 6 2l12 12h-30z" className={styles.glass} />
          {/* Khe cửa, tay nắm, đèn pha, đèn hậu. */}
          <path d="M153 80v34" />
          <path d="M138 101h6M163 101h6" />
          <circle cx={207} cy={105} r={2.5} className={styles.light} />
          <path d="M93 102v5" className={styles.tailLight} />
        </g>
        <Wheel cx={116} />
        <Wheel cx={178} />
      </g>
    </>
  );
}
