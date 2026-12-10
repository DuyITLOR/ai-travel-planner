import styles from './itinerary.module.css';

const STEPS = [
  'Nhập yêu cầu',
  'Agent chấm điểm',
  'Chọn điểm',
  'Dựng lịch',
  'Tự kiểm tra',
  'Xem lại và lưu',
] as const;

/** Sáu bước của luồng lập lịch (artboard W07–W09); `current` là bước đang làm, từ 1. */
export function StepBar({ current }: { current: number }) {
  return (
    <ol className={styles.steps} aria-label="Các bước lập lịch">
      {STEPS.map((label, i) => {
        const n = i + 1;
        const done = n < current;
        return (
          <li
            key={label}
            className={styles.step}
            data-done={done ? '' : undefined}
            aria-current={n === current ? 'step' : undefined}
          >
            <span className={styles.stepNum}>
              {done ? (
                <svg
                  aria-hidden="true"
                  width="14"
                  height="14"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="m5 12.5 4.5 4.5L19 7.5" />
                </svg>
              ) : (
                n
              )}
            </span>
            {label}
            {done && <span className={styles.sr}> (đã xong)</span>}
          </li>
        );
      })}
    </ol>
  );
}
