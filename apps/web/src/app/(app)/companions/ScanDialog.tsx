'use client';

import { useEffect, useId, useRef, useState } from 'react';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import { lora } from '@/lib/fonts';
import styles from './companions.module.css';

export type ScanPhase = 'closed' | 'scanning' | 'done';

/** Các bước hiện lần lượt trong lúc chờ: thật ra server làm cả ba trong một lần gọi. */
const STEPS = [
  'Đang tìm những người cũng bật công khai…',
  'Đang so sở thích, nhịp đi, mức chi và giờ rảnh…',
  'AI đang chấm điểm hợp nhau…',
];
const STEP_MS = 1800;
/** Báo kết quả xong thì tự đóng, để người dùng thấy ngay danh sách. */
const DONE_CLOSE_MS = 2600;

/**
 * Hộp thoại "AI đang rà danh sách" khi bật hồ sơ công khai: bật xong, trang tải lại gợi ý và api
 * gọi model (docs/contract/companions.md mục 4.1), có thể mất vài giây. Hộp thoại cho thấy việc
 * đang chạy, rồi báo tìm được bao nhiêu người. Đóng sớm (Esc, nút X) không huỷ việc đang chạy.
 */
export function ScanDialog({
  phase,
  found,
  scoredBy,
  onClose,
}: {
  phase: ScanPhase;
  found: number;
  scoredBy: 'model' | 'rules' | null;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [step, setStep] = useState(0);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (phase === 'closed') {
      if (dialog.open) dialog.close();
    } else if (!dialog.open) {
      dialog.showModal();
    }
  }, [phase]);

  useEffect(() => {
    if (phase !== 'scanning') return;
    setStep(0);
    const timer = setInterval(() => setStep((s) => Math.min(s + 1, STEPS.length - 1)), STEP_MS);
    return () => clearInterval(timer);
  }, [phase]);

  useEffect(() => {
    if (phase !== 'done') return;
    const timer = setTimeout(onClose, DONE_CLOSE_MS);
    return () => clearTimeout(timer);
  }, [phase, onClose]);

  const done = phase === 'done';
  const title = done ? (found > 0 ? `Tìm thấy ${found} người` : 'Chưa có ai') : 'Đang rà danh sách';
  const status = done
    ? found > 0
      ? scoredBy === 'rules'
        ? 'AI tạm thời không chấm được, điểm tính theo hồ sơ du lịch của hai người.'
        : 'AI đã chấm điểm hợp nhau. Người hợp nhất đứng đầu.'
      : 'Chưa có người nào khác bật công khai. Quay lại sau nhé.'
    : STEPS[step];

  return (
    <dialog
      ref={ref}
      className={`${styles.dialog} ${styles.scanDialog}`}
      aria-labelledby={titleId}
      onClose={onClose}
    >
      <button
        type="button"
        className={`${styles.close} ${styles.scanClose}`}
        onClick={onClose}
        aria-label="Đóng"
      >
        ×
      </button>
      <div className={styles.radar} data-done={done} aria-hidden="true">
        <span className={styles.radarRing} />
        <span className={styles.radarRing} />
        <span className={styles.radarRing} />
        <span className={styles.radarSweep} />
        <span className={styles.radarCore}>
          {done && found > 0 ? <strong>{found}</strong> : <SparkleIcon size={30} />}
        </span>
      </div>
      <h2 id={titleId} className={`${styles.scanTitle} ${lora.className}`}>
        {title}
      </h2>
      <p className={styles.scanStatus} role="status" key={done ? 'done' : step}>
        {status}
      </p>
      {!done && (
        <ol className={styles.scanSteps} aria-hidden="true">
          {STEPS.map((s, i) => (
            <li key={s} data-active={i === step} data-past={i < step} />
          ))}
        </ol>
      )}
      {done && (
        <button type="button" className={styles.pillButton} onClick={onClose}>
          {found > 0 ? 'Xem gợi ý' : 'Đóng'}
        </button>
      )}
    </dialog>
  );
}
