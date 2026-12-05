import Link from 'next/link';
import type { ReactNode } from 'react';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { beVietnamPro } from '@/lib/fonts';
import { currentUser } from '@/lib/supabase/server';
import styles from './home.module.css';

/** Ví dụ minh hoạ trên hero: địa điểm, giờ mở cửa và giá vé lấy từ data/places.json. */
const SAMPLE_DAY = [
  { time: '08:00', name: 'Dinh Độc Lập', area: 'Quận 1', costVnd: 80_000, tag: null },
  {
    time: '10:15',
    name: 'Bảo tàng Chứng tích Chiến tranh',
    area: 'Quận 3',
    costVnd: 60_000,
    tag: null,
  },
  { time: '12:30', name: 'Bún thịt nướng Chị Tuyền', area: 'Quận 1', costVnd: 50_000, tag: null },
  {
    time: '14:30',
    name: 'Là Việt Coffee',
    area: 'Quận 3',
    costVnd: 60_000,
    tag: 'Trong nhà, tránh mưa',
  },
  { time: '17:30', name: 'Saigon Skydeck', area: 'Quận 1', costVnd: 240_000, tag: 'Hoàng hôn' },
];
const SAMPLE_CAP_VND = 600_000;
const sampleTotalVnd = SAMPLE_DAY.reduce((sum, stop) => sum + stop.costVnd, 0);

const PROMISES = [
  'Không đến nơi đang đóng cửa',
  'Không chạy vòng giữa các quận',
  'Không vượt trần chi của ai',
];

type Feature = { title: string; body: string; icon: ReactNode };

const FEATURES: Feature[] = [
  {
    title: 'Lịch trình theo ngày',
    body: 'Nhập ngày đi, khung giờ và ngân sách. Agent chọn điểm từ 150 địa điểm đã được kiểm tra giờ mở cửa và giá.',
    icon: (
      <>
        <rect x="3" y="4.5" width="18" height="16" rx="2.5" />
        <path d="M3 9.5h18M8 2.5v4M16 2.5v4" />
      </>
    ),
  },
  {
    title: 'Chi tiêu cho cả nhóm',
    body: 'Đặt tổng tiền nhóm và trần chi riêng từng người. Kế hoạch không bao giờ vượt mức của người ít tiền nhất.',
    icon: (
      <>
        <circle cx="9" cy="8" r="3.5" />
        <path d="M2.5 20c.6-3.4 3.2-5.5 6.5-5.5s5.9 2.1 6.5 5.5" />
        <path d="M16 4.8a3.5 3.5 0 0 1 0 6.4M18.5 14.9c1.6.8 2.7 2.6 3 5.1" />
      </>
    ),
  },
  {
    title: 'Kiểm tra bằng code',
    body: 'Giờ mở cửa, đường đi xe máy, ngân sách và dự báo mưa được validator kiểm tra trước khi lịch được lưu.',
    icon: (
      <>
        <path d="M12 2.5 4 5.5v6c0 4.8 3.4 8.6 8 10 4.6-1.4 8-5.2 8-10v-6z" />
        <path d="m8.5 12 2.5 2.5 4.5-5" />
      </>
    ),
  },
  {
    title: 'Sổ địa điểm & review',
    body: 'Lưu điểm muốn đi, check-in nơi đã đến, review và chia sẻ khoảnh khắc với bạn bè.',
    icon: (
      <>
        <path d="M6 3h12a1 1 0 0 1 1 1v17l-7-4-7 4V4a1 1 0 0 1 1-1z" />
      </>
    ),
  },
];

const vnd = new Intl.NumberFormat('vi-VN');

function Icon({ children, size = 20 }: { children: ReactNode; size?: number }) {
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {children}
    </svg>
  );
}

export default async function Home() {
  const user = await currentUser();
  const usedPercent = Math.round((sampleTotalVnd * 100) / SAMPLE_CAP_VND);

  return (
    <div className={`${styles.page} ${beVietnamPro.className}`}>
      <div className={styles.backdrop} aria-hidden="true" />

      <header className={styles.header}>
        <Link href="/" className={styles.brand}>
          <span className={styles.brandMark}>
            <Icon>
              <path d="M12 21s-7-6.2-7-11a7 7 0 0 1 14 0c0 4.8-7 11-7 11z" />
              <circle cx="12" cy="10" r="2.5" />
            </Icon>
          </span>
          AI Travel Planner
        </Link>
        <nav aria-label="Điều hướng chính" className={styles.nav}>
          <Link href="/explore" className={styles.navLink}>
            Khám phá
          </Link>
          <Link href="/community" className={styles.navLink}>
            Cộng đồng
          </Link>
        </nav>
        {user ? (
          <form action="/auth/sign-out" method="post" className={styles.account}>
            <span className={styles.email}>{user.email}</span>
            <button type="submit" className={styles.ghostButton}>
              Đăng xuất
            </button>
          </form>
        ) : (
          <Link href={SIGN_IN_PATH} className={styles.ghostButton}>
            Đăng nhập
          </Link>
        )}
      </header>

      <main>
        <section className={styles.hero}>
          <div className={styles.copy}>
            <p className={styles.eyebrow}>
              <span className={styles.pulse} aria-hidden="true" />
              TP.HCM · cuối tuần · nhóm bạn
            </p>
            <h1 className={styles.title}>
              Lên lịch đi chơi Sài Gòn trong vài phút,{' '}
              <span className={styles.highlight}>không phải cả buổi tối.</span>
            </h1>
            <p className={styles.lead}>
              AI Travel Planner dựng lịch trình và kế hoạch chi tiêu theo ngày cho bạn hoặc cả nhóm,
              từ 150 địa điểm đã được kiểm tra giờ mở cửa và giá.
            </p>
            <div className={styles.actions}>
              <Link className={styles.primaryButton} href="/explore">
                Khám phá 150 địa điểm
                <Icon size={18}>
                  <path d="M5 12h14M13 6l6 6-6 6" />
                </Icon>
              </Link>
              <a
                className={styles.secondaryButton}
                href="https://github.com/DuyITLOR/ai-travel-planner"
              >
                <Icon size={18}>
                  <path d="M9 19c-4.3 1.4-4.3-2.5-6-3m12 5v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12.3 12.3 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21" />
                </Icon>
                Xem trên GitHub
              </a>
            </div>
            <ul className={styles.promises}>
              {PROMISES.map((p) => (
                <li key={p}>
                  <Icon size={16}>
                    <path d="m5 12.5 4.5 4.5L19 7.5" />
                  </Icon>
                  {p}
                </li>
              ))}
            </ul>
          </div>

          <figure className={styles.preview}>
            <figcaption className={styles.srOnly}>
              Ví dụ một lịch trình thứ Bảy do agent dựng
            </figcaption>
            <div className={styles.planCard}>
              <div className={styles.planHead}>
                <div>
                  <p className={styles.planKicker}>Ví dụ · Thứ Bảy</p>
                  <p className={styles.planTitle}>Một ngày ở trung tâm</p>
                </div>
                <span className={styles.weather}>
                  <Icon size={16}>
                    <path d="M7 17a4.5 4.5 0 1 1 1-8.9A6 6 0 0 1 19.5 10 3.5 3.5 0 0 1 18 17z" />
                    <path d="M9 20l-.5 1.5M13 20l-.5 1.5M17 20l-.5 1.5" />
                  </Icon>
                  Mưa 15:00
                </span>
              </div>

              <ol className={styles.timeline}>
                {SAMPLE_DAY.map((stop) => (
                  <li key={stop.time} className={styles.stop}>
                    <span className={styles.time}>{stop.time}</span>
                    <span className={styles.dot} aria-hidden="true" />
                    <span className={styles.stopBody}>
                      <span className={styles.stopName}>{stop.name}</span>
                      <span className={styles.stopMeta}>
                        {stop.area}
                        {stop.tag ? <span className={styles.tag}>{stop.tag}</span> : null}
                      </span>
                    </span>
                    <span className={styles.cost}>
                      {stop.costVnd === 0 ? 'Miễn phí' : `${vnd.format(stop.costVnd)}đ`}
                    </span>
                  </li>
                ))}
              </ol>

              <div className={styles.budget}>
                <div className={styles.budgetRow}>
                  <span>Chi mỗi người</span>
                  <span>
                    <strong>{vnd.format(sampleTotalVnd)}đ</strong> / {vnd.format(SAMPLE_CAP_VND)}đ
                  </span>
                </div>
                <div className={styles.bar} aria-hidden="true">
                  <span style={{ width: `${usedPercent}%` }} />
                </div>
              </div>
            </div>

            <div className={`${styles.chip} ${styles.chipTop}`} aria-hidden="true">
              <span className={styles.chipIcon}>
                <Icon size={16}>
                  <path d="m5 12.5 4.5 4.5L19 7.5" />
                </Icon>
              </span>
              Validator: 5/5 điểm đang mở cửa
            </div>
            <div className={`${styles.chip} ${styles.chipBottom}`} aria-hidden="true">
              <span className={`${styles.chipIcon} ${styles.chipIconWarm}`}>
                <Icon size={16}>
                  <circle cx="6" cy="17" r="3" />
                  <circle cx="18" cy="17" r="3" />
                  <path d="M6 17h4l3-6h4l1 6M13 11l-2-4H8" />
                </Icon>
              </span>
              Chặng xe máy gần nhau, không chạy vòng
            </div>
          </figure>
        </section>

        <section className={styles.features} aria-labelledby="features-heading">
          <h2 id="features-heading" className={styles.srOnly}>
            Tính năng
          </h2>
          {FEATURES.map((f) => (
            <article key={f.title} className={styles.card}>
              <span className={styles.cardIcon}>
                <Icon>{f.icon}</Icon>
              </span>
              <h3>{f.title}</h3>
              <p>{f.body}</p>
            </article>
          ))}
        </section>
      </main>

      <footer className={styles.footer}>
        Đồ án CSC13114 · Lê Nhựt Duy · Nguyễn Thành Dâng · Trương Thành Đạt
      </footer>
    </div>
  );
}
