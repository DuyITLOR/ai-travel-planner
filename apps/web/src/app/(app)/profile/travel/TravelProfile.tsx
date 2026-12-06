'use client';

import type { Profile } from '@atp/shared';
import { useEffect, useState } from 'react';
import { avatarUrl } from '@/lib/posts/image';
import {
  EMPTY_PREFERENCES,
  type TravelPreferences,
  loadPreferences,
} from '@/lib/profile/preferences';
import { SUPABASE_URL } from '@/lib/supabase/config';
import type { TravelProfileValues } from './actions';
import type { IdentityDraft } from './IdentityFields';
import { TravelProfileIntro } from './TravelProfileIntro';
import { TravelProfileForm } from './TravelProfileForm';
import { TravelProfileView } from './TravelProfileView';

// Hồ sơ đã lưu thì mở ở chế độ xem; "Cập nhật hồ sơ" chuyển sang form, lưu xong quay lại xem.
// Người chưa lưu lần nào vào thẳng form.

/** Phần hồ sơ công khai mà trang này hiện và sửa (`GET /me`). */
export type PublicProfile = Pick<Profile, 'displayName' | 'bio' | 'avatarPath'>;

function draftOf(profile: PublicProfile): IdentityDraft {
  return {
    displayName: profile.displayName,
    bio: profile.bio ?? '',
    savedAvatar: avatarUrl(SUPABASE_URL, profile.avatarPath),
    pendingAvatar: null,
    removeAvatar: false,
  };
}

export function TravelProfile({
  email,
  userId,
  profile: initialProfile,
  initial,
  updatedAt,
}: {
  email: string | null;
  userId: string;
  profile: PublicProfile;
  initial: TravelProfileValues;
  updatedAt: string | null;
}) {
  const [values, setValues] = useState(initial);
  const [profile, setProfile] = useState(initialProfile);
  const [draft, setDraft] = useState(() => draftOf(initialProfile));
  const [hasSaved, setHasSaved] = useState(updatedAt !== null);
  const [mode, setMode] = useState<'view' | 'edit'>(updatedAt ? 'view' : 'edit');
  const [justSaved, setJustSaved] = useState(false);

  // Điểm đến và thói quen chỉ nằm trong localStorage: đọc sau khi mount để HTML của server và
  // lần render đầu ở trình duyệt giống nhau.
  const [prefs, setPrefs] = useState<TravelPreferences>(EMPTY_PREFERENCES);
  useEffect(() => setPrefs(loadPreferences(userId)), [userId]);

  if (mode === 'view') {
    return (
      <TravelProfileView
        email={email}
        name={profile.displayName}
        bio={profile.bio}
        avatarSrc={avatarUrl(SUPABASE_URL, profile.avatarPath)}
        values={values}
        prefs={prefs}
        justSaved={justSaved}
        onEdit={() => {
          setJustSaved(false);
          setDraft(draftOf(profile));
          setMode('edit');
        }}
      />
    );
  }

  return (
    <>
      <TravelProfileIntro />
      <TravelProfileForm
        initial={values}
        prefs={prefs}
        onPrefsChange={setPrefs}
        identity={draft}
        onIdentityChange={setDraft}
        savedIdentity={profile}
        onIdentitySaved={(saved) => {
          // Cập nhật ngay: nếu bước sau lỗi rồi bấm Huỷ, trang xem vẫn đúng tên và ảnh mới
          // (ảnh cũ đã bị xoá khỏi bucket), và bấm Lưu lại không tải ảnh lên lần nữa.
          setProfile(saved);
          setDraft(draftOf(saved));
        }}
        userId={userId}
        onSaved={(saved) => {
          setValues(saved);
          setHasSaved(true);
          setJustSaved(true);
          setMode('view');
          window.scrollTo({ top: 0, behavior: 'smooth' });
        }}
        onCancel={
          hasSaved
            ? () => {
                // Bỏ mọi thay đổi chưa lưu.
                setPrefs(loadPreferences(userId));
                setMode('view');
              }
            : undefined
        }
      />
    </>
  );
}
