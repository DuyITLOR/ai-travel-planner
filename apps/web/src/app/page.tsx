import Link from 'next/link';
import type { CSSProperties, ReactNode } from 'react';
import { LogoMark } from '@/components/LogoMark';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { beVietnamPro } from '@/lib/fonts';
import { placeImageUrl } from '@/lib/places/images';
import { SUPABASE_URL } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import styles from './home.module.css';

/** Ảnh trong bucket `place-images`; tên file, tên, quận và mô tả lấy từ data/places.json. */
type Photo = { file: string; credit: string };

const HERO: Photo = { file: 'images/p016_1.jpg', credit: 'Kwozyn, CC BY-SA 4.0' };
const INTRO: Photo = { file: 'images/p015_1.jpg', credit: 'Diego Delso, CC BY-SA 3.0' };
const AERIAL: Photo = { file: 'images/p021_1.jpg', credit: 'Allan Henderson, CC BY 2.0' };
const CTA: Photo = { file: 'images/p043_1.jpg', credit: 'Kevin Rutherford, CC BY-SA 2.0' };

type Place = Photo & { id: string; name: string; district: string; blurb: string };

const HIGHLIGHTS: Place[] = [
  {
    id: 'p013',
    name: 'Dinh Độc Lập',
    district: 'Quận 1',
    blurb:
      'Di tích lịch sử quốc gia đặc biệt, công trình kiến trúc hiện đại tiêu biểu của KTS Ngô Viết Thụ.',
    file: 'images/p013_1.jpg',
    credit: 'Balon Greyjoy, CC0',
  },
  {
    id: 'p079',
    name: 'Chợ Bến Thành',
    district: 'Quận 1',
    blurb:
      'Ngôi chợ biểu tượng với tháp đồng hồ, đặc sản, quà lưu niệm và khu ăn uống bánh bèo, bún riêu.',
    file: 'images/p079_1.jpg',
    credit: 'MrTMan, CC BY-SA 2.0',
  },
  {
    id: 'p037',
    name: 'Thảo Cầm Viên Sài Gòn',
    district: 'Quận 1',
    blurb:
      'Vườn thú và vườn bách thảo lâu đời nhất Việt Nam, thành lập năm 1864, hợp cho cả gia đình.',
    file: 'images/p037_1.jpg',
    credit: 'Hoangvantoanajc, CC BY-SA 3.0',
  },
  {
    id: 'p022',
    name: 'Saigon Skydeck',
    district: 'Quận 1',
    blurb:
      'Đài quan sát tầng 49 của tháp Bitexco hình búp sen, ngắm toàn cảnh trung tâm và sông Sài Gòn.',
    file: 'images/p022_2.jpg',
    credit: 'Werner Bayer, CC0',
  },
];

const ESCAPES: Place[] = [
  {
    id: 'p055',
    name: 'Rừng ngập mặn Vàm Sát',
    district: 'Cần Giờ',
    blurb:
      'Đi xuồng xuyên rừng đước, đầm cá sấu, Đầm Dơi và tháp quan sát trong khu dự trữ sinh quyển.',
    file: 'images/p055_1.jpg',
    credit: 'Tho nau, CC BY-SA 3.0',
  },
  {
    id: 'p045',
    name: 'Làng du lịch Bình Quới',
    district: 'Bình Thạnh',
    blurb: 'Không gian miệt vườn Nam Bộ ven sông Sài Gòn, buffet đồng quê cuối tuần và câu cá.',
    file: 'images/p045_1.jpg',
    credit: 'Christophe95, CC BY-SA 4.0',
  },
  {
    id: 'p014',
    name: 'Bưu điện Trung tâm',
    district: 'Quận 1',
    blurb: 'Bưu điện kiến trúc Pháp cuối thế kỷ 19 vẫn hoạt động, mái vòm thép và bản đồ cổ.',
    file: 'images/p014_1.jpg',
    credit: 'Steffen Schmitz, CC BY-SA 4.0',
  },
  {
    id: 'p025',
    name: 'Chùa Ngọc Hoàng',
    district: 'Quận 1',
    blurb: 'Ngôi chùa cổ của cộng đồng người Hoa, nổi tiếng với tượng gỗ và đất nung.',
    file: 'images/p025_1.jpg',
    credit: 'Ymblanter, CC BY-SA 4.0',
  },
];

/** Ví dụ minh hoạ: địa điểm, giờ mở cửa và giá vé lấy từ data/places.json. */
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

type Feature = { title: string; body: string; icon: ReactNode };

const FEATURES: Feature[] = [
  {
    title: 'Lịch trình theo ngày',
    body: 'Chọn từ 150 địa điểm đã kiểm tra giờ mở cửa và giá.',
    icon: (
      <>
        <rect x="3" y="4.5" width="18" height="16" rx="2.5" />
        <path d="M3 9.5h18M8 2.5v4M16 2.5v4" />
      </>
    ),
  },
  {
    title: 'Chi tiêu cả nhóm',
    body: 'Không vượt trần chi của người ít tiền nhất.',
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
    body: 'Giờ mở cửa, đường xe máy, ngân sách và dự báo mưa.',
    icon: (
      <>
        <path d="M12 2.5 4 5.5v6c0 4.8 3.4 8.6 8 10 4.6-1.4 8-5.2 8-10v-6z" />
        <path d="m8.5 12 2.5 2.5 4.5-5" />
      </>
    ),
  },
];

const HERO_WORD = 'SÀI GÒN';
const vnd = new Intl.NumberFormat('vi-VN');
const photo = (p: Photo) => placeImageUrl(SUPABASE_URL, p.file) ?? undefined;
const CREDITS = [HERO, INTRO, ...HIGHLIGHTS, AERIAL, ...ESCAPES, CTA];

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

const Arrow = () => (
  <Icon size={18}>
    <path d="M5 12h14M13 6l6 6-6 6" />
  </Icon>
);

export default async function Home() {
  const user = await currentUser();
  const usedPercent = Math.round((sampleTotalVnd * 100) / SAMPLE_CAP_VND);

  return (
    <div className={`${styles.page} ${beVietnamPro.className}`}>
      <header className={styles.header}>
        <Link href="/" className={styles.brand}>
          <LogoMark className={styles.brandMark} />
          AI Travel Planner
        </Link>
        <nav aria-label="Điều hướng chính" className={styles.nav}>
          <Link href="/explore" className={styles.navLink}>
            Khám phá
          </Link>
          <Link href="/itinerary" className={styles.navLink}>
            Lịch trình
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
        {/* ---------- Hero: ảnh tràn viền, chữ lớn nét mảnh mờ dần ---------- */}
        <section className={styles.hero}>
          {/* Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>. */}
          <img className={styles.heroPhoto} src={photo(HERO)} alt="Nhà hát Thành phố Hồ Chí Minh" />
          <div className={styles.heroShade} aria-hidden="true" />
          <div className={styles.heroInner}>
            <p className={styles.heroKicker}>Một ngày ở</p>
            <h1 className={styles.heroWord} aria-label={HERO_WORD}>
              {[...HERO_WORD].map((ch, i) => (
                <span
                  key={i}
                  aria-hidden="true"
                  style={{ '--i': i } as CSSProperties}
                  className={ch === ' ' ? styles.space : undefined}
                >
                  {ch}
                </span>
              ))}
            </h1>
            <p className={styles.heroLead}>
              Bảo tàng, chợ, món ngon và hoàng hôn trên sông, xếp thành một lịch trình trong vài
              phút.
            </p>
            <div className={styles.heroActions}>
              <Link className={styles.primaryButton} href="/itinerary">
                Lên lịch trình
                <Arrow />
              </Link>
              <Link className={styles.glassButton} href="/explore">
                Khám phá 150 địa điểm
              </Link>
            </div>
          </div>
        </section>

        {/* ---------- Giới thiệu: tiêu đề hai độ đậm + ảnh dọc ---------- */}
        <section className={`${styles.section} ${styles.intro}`}>
          <div className={styles.introCopy}>
            <h2 className={styles.display}>
              sài gòn <span>trong một ngày</span>
            </h2>
            <p className={styles.body}>
              AI Travel Planner dựng lịch trình và kế hoạch chi tiêu theo ngày cho bạn hoặc cả nhóm.
              Không đến nơi đang đóng cửa, không chạy vòng giữa các quận, không vượt trần chi của
              ai.
            </p>
            <ul className={styles.featureList}>
              {FEATURES.map((f) => (
                <li key={f.title} className={`${styles.feature} ${styles.reveal}`}>
                  <span className={styles.featureIcon}>
                    <Icon>{f.icon}</Icon>
                  </span>
                  <strong>{f.title}</strong>
                  <span>{f.body}</span>
                </li>
              ))}
            </ul>
          </div>
          <img
            className={`${styles.introPhoto} ${styles.reveal}`}
            src={photo(INTRO)}
            alt="Nhà thờ Đức Bà Sài Gòn"
            loading="lazy"
            decoding="async"
          />
        </section>

        {/* ---------- Hàng thẻ điểm đến ---------- */}
        <section className={styles.section} aria-labelledby="highlights-heading">
          <p className={styles.kicker}>Những nơi khiến bạn muốn đi ngay</p>
          <h2 id="highlights-heading" className={styles.srOnly}>
            Điểm đến nổi bật
          </h2>
          <ul className={styles.rail}>
            {HIGHLIGHTS.map((p) => (
              <li key={p.id} className={styles.reveal}>
                <Link href={`/places/${p.id}`} className={styles.railCard}>
                  <span className={styles.railPhoto}>
                    <img src={photo(p)} alt="" loading="lazy" decoding="async" />
                  </span>
                  <strong>{p.name}</strong>
                  <span>{p.blurb}</span>
                </Link>
              </li>
            ))}
          </ul>
        </section>

        {/* ---------- Ảnh toàn cảnh + lịch mẫu ---------- */}
        <section className={styles.section} aria-labelledby="sample-heading">
          <div className={`${styles.wide} ${styles.reveal}`}>
            <img
              className={styles.widePhoto}
              src={photo(AERIAL)}
              alt="Toàn cảnh TP.HCM và sông Sài Gòn"
              loading="lazy"
              decoding="async"
            />
            <div className={styles.wideText}>
              <h2 id="sample-heading">Một lịch trình, kiểm tra từng điểm</h2>
              <p>
                Agent chọn điểm, validator kiểm giờ mở cửa, chặng xe máy, ngân sách và dự báo mưa
                trước khi lịch được lưu.
              </p>
            </div>

            <figure className={styles.planCard}>
              <figcaption className={styles.planHead}>
                <span>
                  <span className={styles.planKicker}>Ví dụ · Thứ Bảy</span>
                  <span className={styles.planTitle}>Một ngày ở trung tâm</span>
                </span>
                <span className={styles.weather}>Mưa 15:00</span>
              </figcaption>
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
                    <span className={styles.cost}>{vnd.format(stop.costVnd)}đ</span>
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
            </figure>
          </div>
        </section>

        {/* ---------- Thẻ ảnh phủ chữ, nhãn quận, huy hiệu tròn ---------- */}
        <section className={styles.section} aria-labelledby="escapes-heading">
          <h2 id="escapes-heading" className={styles.display}>
            đổi gió <span>cuối tuần</span>
          </h2>
          <ul className={styles.escapes}>
            {ESCAPES.map((p) => (
              <li key={p.id} className={styles.reveal}>
                <Link href={`/places/${p.id}`} className={styles.escape}>
                  <img src={photo(p)} alt="" loading="lazy" decoding="async" />
                  <span className={styles.badge} aria-hidden="true">
                    Thêm vào lịch
                  </span>
                  <span className={styles.escapeText}>
                    <span className={styles.pill}>{p.district}</span>
                    <strong>{p.name}</strong>
                    <span>{p.blurb}</span>
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </section>

        {/* ---------- Banner kêu gọi ---------- */}
        <section className={`${styles.section} ${styles.ctaWrap}`}>
          <div className={`${styles.cta} ${styles.reveal}`}>
            <img src={photo(CTA)} alt="" loading="lazy" decoding="async" />
            <h2>Lên lịch cho cuối tuần này</h2>
            <Link className={styles.whiteButton} href="/itinerary">
              Bắt đầu ngay
              <Arrow />
            </Link>
          </div>
        </section>
      </main>

      <footer className={styles.footer}>
        <div className={styles.footerTop}>
          <div>
            <p className={styles.footerBrand}>
              <LogoMark className={styles.brandMark} />
              AI Travel Planner
            </p>
            <p>Đồ án CSC13114 · Lê Nhựt Duy · Nguyễn Thành Dâng · Trương Thành Đạt</p>
          </div>
          <nav aria-label="Liên kết cuối trang" className={styles.footerLinks}>
            <Link href="/explore">Khám phá</Link>
            <Link href="/itinerary">Lịch trình</Link>
            <Link href="/community">Cộng đồng</Link>
            <a href="https://github.com/DuyITLOR/ai-travel-planner">GitHub</a>
          </nav>
        </div>
        <p className={styles.credits}>
          Ảnh: {[...new Set(CREDITS.map((c) => c.credit))].join(' · ')}.
        </p>
      </footer>
    </div>
  );
}
