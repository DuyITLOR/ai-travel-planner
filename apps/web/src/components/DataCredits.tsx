import styles from './DataCredits.module.css';

/**
 * Ghi nguồn dữ liệu cho mọi trang trong app (brief mục 6, rubric PA#3 tiêu chí 1): bản đồ và toạ độ
 * từ OpenStreetMap, ảnh từ Wikimedia Commons (tác giả và giấy phép ghi dưới từng ảnh), thời tiết từ
 * Open-Meteo.
 */
export function DataCredits() {
  return (
    <footer className={styles.credits} aria-label="Nguồn dữ liệu">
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
    </footer>
  );
}
