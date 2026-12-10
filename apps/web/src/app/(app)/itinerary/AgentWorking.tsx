'use client';

import { type ReactNode, useEffect, useState } from 'react';
import styles from './itinerary.module.css';

/**
 * Giây bắt đầu của từng dòng. Api không báo Agent đang ở bước nào (docs/contract/agent.md 4.1),
 * nên đây chỉ là nhịp hiển thị: dòng cuối luôn ở trạng thái "đang làm" cho tới khi có câu trả lời.
 */
const STEP_AT = [0, 8, 20];

/** Bước 2 và 4: Agent đang chạy ở nền (tối đa khoảng 3,5 phút), có đếm giây và nút huỷ. */
export function AgentWorking({
  scene,
  title,
  lines,
  onCancel,
}: {
  /** Cảnh động trang trí phía trên tiêu đề. */
  scene: ReactNode;
  title: string;
  lines: string[];
  onCancel: () => void;
}) {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(timer);
  }, []);

  const last = lines.length - 1;
  let active = 0;
  STEP_AT.forEach((at, i) => {
    if (seconds >= at) active = i;
  });
  active = Math.min(active, last);

  return (
    <section className={styles.working} aria-labelledby="working-title">
      {scene}

      <h2 id="working-title" className={styles.workingTitle}>
        {title}
      </h2>

      <span className={styles.scanBar} aria-hidden="true">
        <span />
      </span>

      <ol className={styles.workingList}>
        {lines.map((line, i) => {
          const state = i < active ? 'done' : i === active ? 'active' : 'todo';
          return (
            <li key={line} className={styles.workStep} data-state={state}>
              <span className={styles.workMark} aria-hidden="true">
                {state === 'done' && (
                  <svg
                    width="12"
                    height="12"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="3.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  >
                    <path d="m5 12.5 4.5 4.5L19 7.5" />
                  </svg>
                )}
              </span>
              <span className={styles.workText}>{line}</span>
            </li>
          );
        })}
      </ol>

      {/* Chỉ đọc một lần cho trình đọc màn hình; số giây đổi mỗi giây nên để ngoài vùng live. */}
      <p role="status" className={styles.sr}>
        {title}
      </p>
      <p className={styles.workingTime}>{seconds} giây · Agent có thể suy nghĩ tới 5 phút</p>
      <button type="button" className={styles.secondary} onClick={onCancel}>
        Huỷ
      </button>
    </section>
  );
}
