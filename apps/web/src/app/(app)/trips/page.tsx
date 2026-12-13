import type { Metadata } from 'next';
import Link from 'next/link';
import { SIGN_IN_PATH, tripPath } from '@/lib/auth/routes';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import { listTrips } from '@/lib/trips/api';
import { CreateTripForm } from './CreateTripForm';
import { vnd } from './format';
import styles from './trips.module.css';

export const metadata: Metadata = { title: 'Nhóm đi chơi · AI Travel Planner' };

export default async function TripsPage() {
  // `/trips` cần đăng nhập: middleware đã chuyển khách sang trang đăng nhập. Nhánh dưới chỉ để
  // trang vẫn rõ ràng khi Supabase chưa cấu hình hay phiên vừa hết.
  const user = isSupabaseConfigured ? await currentUser() : null;
  return (
    <main className={styles.page}>
      <div className={styles.panel}>
        <header className={styles.intro}>
          <span className={styles.eyebrow}>Nhóm đi chơi</span>
          <h1 className={styles.title}>Đi cùng nhau, chi vừa túi mọi người</h1>
          <p className={styles.lead}>
            Đặt một tổng ngân sách cho cả nhóm, gửi link mời cho bạn bè (dùng được 7 ngày), và mỗi
            người tự đặt mức chi tối đa của mình. Lịch trình của nhóm sẽ không vượt mức thấp nhất.
          </p>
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
    <>
      <section className={styles.section} aria-labelledby="new-trip">
        <h2 id="new-trip" className={styles.sectionTitle}>
          Tạo nhóm mới
        </h2>
        <CreateTripForm />
      </section>
      <section className={styles.section} aria-labelledby="my-trips">
        <h2 id="my-trips" className={styles.sectionTitle}>
          Nhóm của bạn
        </h2>
        {list === null ? (
          <p role="alert" className={styles.alert}>
            Chưa tải được danh sách nhóm. Thử tải lại trang sau ít phút.
          </p>
        ) : list.trips.length === 0 ? (
          <p className={styles.hint}>
            Bạn chưa ở nhóm nào. Tạo một nhóm ở trên, hoặc mở link mời bạn bè gửi.
          </p>
        ) : (
          <ul className={styles.list}>
            {list.trips.map((t) => (
              <li key={t.id}>
                <Link href={tripPath(t.id)} className={styles.tripLink}>
                  <span className={styles.tripName}>{t.name}</span>
                  <span className={styles.tripMeta}>
                    {t.members.length} người · tổng {vnd(t.budgetVnd)}
                    {t.members.some((m) => m.isMe && m.isOwner) ? ' · bạn tạo' : ''}
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
