import type { WeatherDay } from '@atp/shared';
import appStyles from '@/app/(app)/app.module.css';
import { getWeather, saigonToday } from '@/lib/weather';
import styles from './weather.module.css';

/** Số ngày hiện trên dải; api trả 14 (docs/contract/weather.md mục 3). */
const SHOWN_DAYS = 7;

/** Thứ viết tắt hiện ra, và tên đủ cho trình đọc màn hình; chỉ số là `getUTCDay()`. */
const WEEKDAYS = [
  { short: 'CN', full: 'Chủ nhật' },
  { short: 'T2', full: 'Thứ Hai' },
  { short: 'T3', full: 'Thứ Ba' },
  { short: 'T4', full: 'Thứ Tư' },
  { short: 'T5', full: 'Thứ Năm' },
  { short: 'T6', full: 'Thứ Sáu' },
  { short: 'T7', full: 'Thứ Bảy' },
];

type Sky = 'sun' | 'cloud' | 'rain' | 'storm';

/** Nhóm mã WMO để chọn hình; nghĩa nằm ở `summary`, hình chỉ để trang trí. */
function skyOf(code: number): Sky {
  if (code <= 1) return 'sun';
  if (code >= 95) return 'storm';
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 86)) return 'rain';
  return 'cloud';
}

/** `YYYY-MM-DD` giờ Sài Gòn → thứ và "09/12", tính trên lịch, không qua múi giờ của máy. */
function dayLabel(day: string): { short: string; full: string; date: string } {
  const [y = 0, m = 1, d = 1] = day.split('-').map(Number);
  const weekday = WEEKDAYS[new Date(Date.UTC(y, m - 1, d)).getUTCDay()] ?? { short: '', full: '' };
  return { ...weekday, date: `${String(d).padStart(2, '0')}/${String(m).padStart(2, '0')}` };
}

function degrees(c: number | null): string {
  return c === null ? '–' : `${Math.round(c)}°`;
}

function SkyIcon({ sky }: { sky: Sky }) {
  return (
    <svg className={styles.icon} viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      {sky === 'sun' ? (
        <>
          <circle cx="12" cy="12" r="4.5" />
          <path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1" />
        </>
      ) : (
        <path d="M7 17h10a4 4 0 0 0 .4-8 5.5 5.5 0 0 0-10.6 1.5A3.3 3.3 0 0 0 7 17Z" />
      )}
      {sky === 'rain' && <path d="M8 20l-1 2M12 20l-1 2M16 20l-1 2" />}
      {sky === 'storm' && <path d="M12 17l-2 3h3l-2 3" />}
    </svg>
  );
}

function Day({ day, isToday }: { day: WeatherDay; isToday: boolean }) {
  const { short, full, date } = dayLabel(day.day);
  const classes = [styles.day, day.rainy ? styles.rainy : '', day.holiday ? styles.holidayDay : '']
    .filter(Boolean)
    .join(' ');
  return (
    <li className={classes}>
      <p className={styles.when}>
        {isToday ? (
          <span className={styles.weekday}>Hôm nay</span>
        ) : (
          <span className={styles.weekday}>
            <span aria-hidden="true">{short}</span>
            <span className={appStyles.sr}>{full}</span>
          </span>
        )}
        <span className={styles.date}>{date}</span>
      </p>
      <SkyIcon sky={skyOf(day.weatherCode)} />
      <p className={styles.summary}>{day.summary}</p>
      <p className={styles.temp}>
        <span className={appStyles.sr}>Cao nhất </span>
        {degrees(day.tempMaxC)}
        <span className={styles.tempMin}>
          <span className={appStyles.sr}>, thấp nhất </span>
          <span aria-hidden="true"> / </span>
          {degrees(day.tempMinC)}
        </span>
      </p>
      <p className={styles.rain}>Mưa {day.rainProbabilityMax}%</p>
      {day.rainy && <p className={styles.rainyTag}>Dễ mưa</p>}
      {day.holiday && <p className={styles.holiday}>Lễ: {day.holiday.name}</p>}
    </li>
  );
}

/**
 * Dải dự báo 7 ngày ở trang Khám phá. Tự gọi api để trang không phải chờ (bọc trong
 * `<Suspense>`); lỗi hay hết giờ chờ thành một dòng.
 */
export async function WeatherStrip() {
  const weather = await getWeather();
  const today = saigonToday();
  // api cắt 14 ngày từ hôm nay; bỏ ngày đã qua phòng khi trang được dựng quanh nửa đêm.
  const days = weather?.days.filter((d) => d.day >= today).slice(0, SHOWN_DAYS) ?? [];
  if (!weather || days.length === 0) {
    return <p className={styles.unavailable}>Chưa lấy được dự báo thời tiết.</p>;
  }
  return (
    <section className={styles.strip} aria-labelledby="weather-heading">
      <div className={styles.head}>
        <h2 id="weather-heading" className={styles.heading}>
          Thời tiết 7 ngày tới · {weather.location.name}
        </h2>
        <p className={styles.credit}>
          Dự báo:{' '}
          <a href="https://open-meteo.com/" target="_blank" rel="noopener noreferrer">
            Open-Meteo
          </a>{' '}
          (CC BY 4.0)
        </p>
      </div>
      <ol className={styles.days} aria-label="Dự báo theo ngày" tabIndex={0}>
        {days.map((d) => (
          <Day key={d.day} day={d} isToday={d.day === today} />
        ))}
      </ol>
      {!weather.holidaysAvailable && (
        <p className={styles.note}>Chưa lấy được danh sách ngày lễ.</p>
      )}
    </section>
  );
}

/** Chỗ của dải thời tiết khi api chưa trả lời. */
export function WeatherStripFallback() {
  return (
    <p className={styles.unavailable} role="status">
      Đang tải dự báo thời tiết…
    </p>
  );
}
