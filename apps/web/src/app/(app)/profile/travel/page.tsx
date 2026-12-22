import type { Metadata } from 'next';
import Link from 'next/link';
import { SIGN_IN_PATH, TRAVEL_PROFILE_PATH } from '@/lib/auth/routes';
import { fetchMyApplication } from '@/lib/business/api';
import { fetchMe } from '@/lib/posts/api';
import { placeOptions } from '@/lib/posts/queries';
import { fetchTravelProfile } from '@/lib/profile/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import { BusinessAccount } from './BusinessAccount';
import styles from './travel.module.css';
import { TravelProfile } from './TravelProfile';
import { TravelProfileIntro } from './TravelProfileIntro';

export const metadata: Metadata = { title: 'Hồ sơ du lịch · AI Travel Planner' };

export default async function TravelProfilePage() {
  // `/profile` là tiền tố cần đăng nhập: middleware đã chuyển khách sang trang đăng nhập.
  // Hai nhánh dưới chỉ để trang vẫn hiện rõ ràng khi Supabase chưa cấu hình hay phiên vừa hết.
  const user = isSupabaseConfigured ? await currentUser() : null;

  return (
    <main className={styles.page}>
      <div className={styles.panel}>
        {user ? <SignedIn email={user.email ?? null} userId={user.id} /> : <SignedOut />}
      </div>
    </main>
  );
}

function SignedOut() {
  return (
    <>
      <TravelProfileIntro />
      {isSupabaseConfigured ? (
        <p className={styles.alert}>
          Bạn cần <Link href={SIGN_IN_PATH}>đăng nhập</Link> để sửa hồ sơ du lịch.
        </p>
      ) : (
        <p className={styles.alert}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      )}
    </>
  );
}

async function SignedIn({ email, userId }: { email: string | null; userId: string }) {
  // Hồ sơ đến từ api Rust. api tắt hay lỗi thì báo, không hiện form rỗng hay điền tạm: lưu form
  // đó sẽ ghi đè hồ sơ đang có (kể cả tên và giới thiệu hiện trên mọi bài đăng).
  const [profile, me, application, places] = await Promise.all([
    fetchTravelProfile().catch((e: unknown) => {
      const what = e instanceof Error ? e.message : String(e);
      console.warn(`[profile] load travel profile failed: ${what}`);
      return null;
    }),
    // Tên, giới thiệu, ảnh đại diện.
    fetchMe().catch((e: unknown) => {
      const what = e instanceof Error ? e.message : String(e);
      console.warn(`[profile] load public profile failed: ${what}`);
      return null;
    }),
    // Đơn doanh nghiệp: lỗi thì khối doanh nghiệp tự báo, phần hồ sơ vẫn hiện.
    fetchMyApplication().catch((e: unknown) => {
      const what = e instanceof Error ? e.message : String(e);
      console.warn(`[profile] load business application failed: ${what}`);
      return undefined;
    }),
    placeOptions().catch((e: unknown) => {
      const what = e instanceof Error ? e.message : String(e);
      console.warn(`[profile] load places failed: ${what}`);
      return [];
    }),
  ]);
  if (!profile || !me) {
    return (
      <>
        <TravelProfileIntro />
        <p role="alert" className={styles.alert}>
          Chưa tải được hồ sơ của bạn. <Link href={TRAVEL_PROFILE_PATH}>Thử lại</Link> sau ít phút.
        </p>
      </>
    );
  }
  return (
    <>
      <TravelProfile
        email={email}
        userId={userId}
        profile={{ displayName: me.displayName, bio: me.bio, avatarPath: me.avatarPath }}
        updatedAt={profile.updatedAt}
        initial={{
          interests: profile.interests,
          pace: profile.pace,
          dailyBudget: profile.dailyBudget,
          freeTimes: profile.freeTimes,
        }}
      />
      <BusinessAccount
        isVerifiedBusiness={me.isVerifiedBusiness}
        application={application}
        places={places}
      />
    </>
  );
}
