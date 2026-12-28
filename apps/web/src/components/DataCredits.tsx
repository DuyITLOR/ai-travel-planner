import { Suspense } from 'react';
import { apiVersion } from '@/lib/version';
import styles from './DataCredits.module.css';

/** "Phiên bản <commit>" của api đang chạy; không đọc được thì không hiện gì. */
async function AppVersion({ dot = true }: { dot?: boolean }) {
  const commit = await apiVersion();
  if (!commit) return null;
  return (
    <>
      {dot && <span aria-hidden="true">·</span>}
      <span>
        Phiên bản <code>{commit}</code>
      </span>
    </>
  );
}

/**
 * Ghi nguồn dữ liệu cho mọi trang trong app (brief mục 6, rubric PA#3 tiêu chí 1): bản đồ và toạ độ
 * từ OpenStreetMap, ảnh từ Wikimedia Commons (tác giả và giấy phép ghi dưới từng ảnh), thời tiết từ
 * Open-Meteo; và commit của api đang chạy, đọc sau (Suspense) để không chặn trang.
 *
 * `compact`: cho cột hẹp (danh sách tin nhắn), nguồn gập trong "Nguồn dữ liệu", phiên bản luôn hiện.
 */
export function DataCredits({ compact = false }: { compact?: boolean }) {
  if (compact) {
    return (
      <footer className={styles.compact} aria-label="Nguồn dữ liệu">
        <details>
          <summary>Nguồn dữ liệu</summary>
          <p>
            <Sources />
          </p>
        </details>
        <Suspense fallback={null}>
          <AppVersion dot={false} />
        </Suspense>
      </footer>
    );
  }
  return (
    <footer className={styles.credits} aria-label="Nguồn dữ liệu">
      <Sources />
      <Suspense fallback={null}>
        <AppVersion />
      </Suspense>
    </footer>
  );
}

function Sources() {
  return (
    <>
      <span>
        Bản đồ ©{' '}
        <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">
          OpenStreetMap
        </a>{' '}
        contributors
      </span>
      <span aria-hidden="true">·</span>
      <span>
        Ảnh:{' '}
        <a href="https://commons.wikimedia.org/" target="_blank" rel="noopener noreferrer">
          Wikimedia Commons
        </a>{' '}
        và nguồn ghi dưới từng ảnh
      </span>
      <span aria-hidden="true">·</span>
      <span>
        Thời tiết:{' '}
        <a href="https://open-meteo.com/" target="_blank" rel="noopener noreferrer">
          Open-Meteo
        </a>
      </span>
    </>
  );
}
