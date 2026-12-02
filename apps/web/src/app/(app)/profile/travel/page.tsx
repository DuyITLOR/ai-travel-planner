import type { Metadata } from 'next';
import Link from 'next/link';
import { SIGN_IN_PATH, TRAVEL_PROFILE_PATH } from '@/lib/auth/routes';
import { fetchTravelProfile } from '@/lib/profile/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import styles from './travel.module.css';
import { TravelProfileForm } from './TravelProfileForm';

export const metadata: Metadata = { title: 'Hồ sơ du lịch · AI Travel Planner' };

export default async function TravelProfilePage() {
  // `/profile` là tiền tố cần đăng nhập: middleware đã chuyển khách sang trang đăng nhập.
  // Hai nhánh dưới chỉ để trang vẫn hiện rõ ràng khi Supabase chưa cấu hình hay phiên vừa hết.
  const user = isSupabaseConfigured ? await currentUser() : null;

  return (
    <main className={styles.page}>
      <div className={styles.panel}>
        <div className={styles.intro}>
          <span className={styles.eyebrow}>Hồ sơ du lịch · mất khoảng 30 giây</span>
          <h1 className={styles.title}>Bạn thích đi chơi kiểu nào?</h1>
          <p className={styles.lead}>
            Agent dùng các lựa chọn này để chấm độ phù hợp của từng địa điểm. Bạn đổi lại được bất
            cứ lúc nào.
          </p>
        </div>
        {user ? <SignedIn /> : <SignedOut />}
      </div>
    </main>
  );
}

function SignedOut() {
  if (!isSupabaseConfigured) {
    return (
      <p className={styles.alert}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
    );
  }
  return (
    <p className={styles.alert}>
      Bạn cần <Link href={SIGN_IN_PATH}>đăng nhập</Link> để sửa hồ sơ du lịch.
    </p>
  );
}

async function SignedIn() {
  // Hồ sơ đến từ api Rust. api tắt hay lỗi thì báo, không hiện form rỗng: lưu một form rỗng
  // sẽ ghi đè hồ sơ đang có.
  const profile = await fetchTravelProfile().catch((e: unknown) => {
    const what = e instanceof Error ? e.message : String(e);
    console.warn(`[profile] load travel profile failed: ${what}`);
    return null;
  });
  if (!profile) {
    return (
      <p role="alert" className={styles.alert}>
        Chưa tải được hồ sơ của bạn. <Link href={TRAVEL_PROFILE_PATH}>Thử lại</Link> sau ít phút.
      </p>
    );
  }
  return (
    <TravelProfileForm
      initial={{
        interests: profile.interests,
        pace: profile.pace,
        dailyBudget: profile.dailyBudget,
        freeTimes: profile.freeTimes,
      }}
    />
  );
}
