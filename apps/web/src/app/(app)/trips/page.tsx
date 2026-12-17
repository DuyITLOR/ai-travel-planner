import { TRIP_MAX_MEMBERS, type Trip } from '@atp/shared';
import type { Metadata } from 'next';
import Link from 'next/link';
import { ChevronRightIcon } from '@/components/icons/ChevronRightIcon';
import { PlusIcon } from '@/components/icons/PlusIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { SIGN_IN_PATH, tripPath } from '@/lib/auth/routes';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import { listTrips } from '@/lib/trips/api';
import { AvatarStack } from './AvatarStack';
import { CreateTripForm } from './CreateTripForm';
import { SeatMeter } from './SeatMeter';
import { vnd } from './format';
import styles from './trips.module.css';

export const metadata: Metadata = { title: 'Nhóm đi chơi · AI Travel Planner' };

const STEPS = [
  { title: 'Tạo nhóm', text: 'Đặt tên và tổng ngân sách cho cả nhóm.' },
  { title: 'Gửi link mời', text: 'Link dùng được 7 ngày, tối đa 8 người.' },
  { title: 'Mỗi người đặt mức chi', text: 'Lịch của nhóm không vượt mức thấp nhất.' },
];

export default async function TripsPage() {
  // `/trips` cần đăng nhập: middleware đã chuyển khách sang trang đăng nhập. Nhánh dưới chỉ để
  // trang vẫn rõ ràng khi Supabase chưa cấu hình hay phiên vừa hết.
  const user = isSupabaseConfigured ? await currentUser() : null;
  return (
    <main className={styles.page}>
      <div className={styles.wrap}>
        <header className={styles.hero}>
          <div className={styles.heroText}>
            <span className={styles.eyebrow}>Nhóm đi chơi</span>
            <h1 className={styles.title}>Đi cùng nhau, chi vừa túi mọi người</h1>
            <p className={styles.lead}>
              Một tổng ngân sách cho cả nhóm, mỗi người tự đặt mức chi tối đa của mình.
            </p>
          </div>
          <ol className={styles.steps}>
            {STEPS.map((s, i) => (
              <li key={s.title} className={styles.step}>
                <span className={styles.stepNumber} aria-hidden="true">
                  {i + 1}
                </span>
                <span className={styles.stepText}>
                  <strong>{s.title}</strong>
                  {s.text}
                </span>
              </li>
            ))}
          </ol>
        </header>
        {user ? (
          <SignedIn />
        ) : (
          <p className={styles.alert}>
            Bạn cần <Link href={SIGN_IN_PATH}>đăng nhập</Link> để tạo hay vào nhóm.
          </p>
        )}
      </div>
    </main>
  );
}

async function SignedIn() {
  const list = await listTrips().catch((e: unknown) => {
    const what = e instanceof Error ? e.message : String(e);
    console.warn(`[trips] list failed: ${what}`);
    return null;
  });
  return (
    <div className={styles.grid}>
      <section className={styles.mainColumn} aria-labelledby="my-trips">
        <div className={styles.sectionHead}>
          <h2 id="my-trips" className={styles.sectionTitle}>
            Nhóm của bạn
          </h2>
          {list && list.trips.length > 0 ? (
            <span className={styles.count}>{list.trips.length} nhóm</span>
          ) : null}
        </div>
        {list === null ? (
          <p role="alert" className={styles.alert}>
            Chưa tải được danh sách nhóm. Thử tải lại trang sau ít phút.
          </p>
        ) : list.trips.length === 0 ? (
          <div className={styles.empty}>
            <span className={styles.emptyIcon}>
              <UsersIcon size={28} />
            </span>
            <p className={styles.emptyTitle}>Bạn chưa ở nhóm nào</p>
            <p className={styles.hint}>
              Tạo một nhóm rồi gửi link mời, hoặc mở link mời bạn bè gửi cho bạn.
            </p>
            <a href="#trip-name" className={`${styles.secondary} ${styles.buttonLink}`}>
              <PlusIcon size={18} />
              Tạo nhóm đầu tiên
            </a>
          </div>
        ) : (
          <ul className={styles.cards}>
            {list.trips.map((t) => (
              <li key={t.id}>
                <TripCard trip={t} />
              </li>
            ))}
          </ul>
        )}
      </section>

      <aside className={styles.sideColumn} aria-labelledby="new-trip">
        <section className={`${styles.card} ${styles.sticky}`}>
          <div className={styles.cardHead}>
            <span className={styles.iconChip}>
              <PlusIcon size={18} />
            </span>
            <div>
              <h2 id="new-trip" className={styles.cardTitle}>
                Tạo nhóm mới
              </h2>
              <p className={styles.hint}>Bạn là người tạo, đổi được tên và ngân sách sau.</p>
            </div>
          </div>
          <CreateTripForm />
        </section>
      </aside>
    </div>
  );
}

function TripCard({ trip }: { trip: Trip }) {
  const mine = trip.members.some((m) => m.isMe && m.isOwner);
  return (
    <Link href={tripPath(trip.id)} className={styles.tripCard}>
      <span className={styles.tripCardTop}>
        <span className={styles.tripName}>{trip.name}</span>
        {mine ? <span className={styles.badge}>Bạn tạo</span> : null}
      </span>
      <span className={styles.tripPeople}>
        <AvatarStack members={trip.members} />
        <span className={styles.tripMeta}>
          {trip.members.length} / {TRIP_MAX_MEMBERS} người
        </span>
      </span>
      <SeatMeter taken={trip.members.length} />
      <span className={styles.tripFigures}>
        <span>
          <span className={styles.figureLabel}>Tổng ngân sách</span>
          <span className={styles.figureValue}>{vnd(trip.budgetVnd)}</span>
        </span>
        <span>
          <span className={styles.figureLabel}>Mức chi thấp nhất</span>
          <span className={styles.figureValue}>
            {trip.lowestCapVnd === null ? 'Chưa ai đặt' : vnd(trip.lowestCapVnd)}
          </span>
        </span>
      </span>
      <span className={styles.tripOpen}>
        Mở nhóm
        <ChevronRightIcon size={16} />
      </span>
    </Link>
  );
}
