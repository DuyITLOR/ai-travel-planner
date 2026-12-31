'use client';

import { DAILY_BUDGETS, FREE_TIMES, INTERESTS, PACES } from '@atp/shared';
import type { Profile } from '@atp/shared';
import {
  type Dispatch,
  type SetStateAction,
  useActionState,
  useEffect,
  useState,
  useTransition,
} from 'react';
import {
  DAILY_BUDGET_LABEL,
  FREE_TIME_LABEL,
  PACE_LABEL,
  interestLabel,
} from '@/lib/profile/labels';
import { AVATAR_BUCKET, newImagePath } from '@/lib/posts/image';
import { type TravelPreferences, savePreferences } from '@/lib/profile/preferences';
import { supabaseBrowser } from '@/lib/supabase/client';
import {
  type TravelProfileFormState,
  type TravelProfileValues,
  saveTravelProfile,
} from './actions';
import { type IdentityDraft, IdentityFields } from './IdentityFields';
import { type AvatarChange, saveIdentity } from './identityActions';
import type { PublicProfile } from './TravelProfile';
import { TravelPreferencesFields } from './TravelPreferencesFields';
import styles from './travel.module.css';

/** Nên chọn ít nhất chừng này sở thích để gợi ý có ý nghĩa. Chỉ là lời khuyên. */
const SUGGESTED_INTERESTS = 3;

type Props = {
  initial: TravelProfileValues;
  /** Điểm đến và thói quen (localStorage), do TravelProfile giữ. */
  prefs: TravelPreferences;
  onPrefsChange: (next: TravelPreferences) => void;
  /** Tên, giới thiệu, ảnh đại diện đang sửa, do TravelProfile giữ. */
  identity: IdentityDraft;
  onIdentityChange: Dispatch<SetStateAction<IdentityDraft>>;
  /** Tên, giới thiệu, ảnh đang lưu trên server: không đổi gì thì không gọi `PATCH /me`. */
  savedIdentity: PublicProfile;
  /** `PATCH /me` xong: báo lên ngay, kể cả khi bước lưu hồ sơ du lịch sau đó lỗi. */
  onIdentitySaved: (profile: Profile) => void;
  /** Id người dùng: thư mục ảnh trong bucket ("<user id>/") và khoá localStorage. */
  userId: string;
  /** Lưu xong cả hai phần: hồ sơ du lịch đã lưu và thời điểm lưu (ms). */
  onSaved: (values: TravelProfileValues, savedAt: number) => void;
  /** Có khi hồ sơ đã lưu trước đó: quay lại trang xem, bỏ thay đổi. */
  onCancel?: () => void;
};

export function TravelProfileForm({
  initial,
  prefs,
  onPrefsChange,
  identity,
  onIdentityChange,
  savedIdentity,
  onIdentitySaved,
  userId,
  onSaved,
  onCancel,
}: Props) {
  const [state, formAction] = useActionState<TravelProfileFormState, FormData>(saveTravelProfile, {
    values: initial,
  });
  const { values } = state;
  const knownPace = (PACES as readonly string[]).includes(values.pace ?? '');
  const knownBudget = (DAILY_BUDGETS as readonly string[]).includes(values.dailyBudget ?? '');
  const [localSaveFailed, setLocalSaveFailed] = useState(false);
  const [identityError, setIdentityError] = useState<string | null>(null);
  const [saving, startSaving] = useTransition();
  const [avatarBusy, setAvatarBusy] = useState(false);

  // Action trả về `savedAt` mới mỗi lần lưu hồ sơ du lịch thành công. Lúc đó mới ghi điểm
  // đến/thói quen vào localStorage (lỗi giữa chừng thì "Huỷ" vẫn về bản cũ), rồi chuyển sang
  // trang xem. Trình duyệt không cho ghi thì ở lại form để thấy thông báo.
  useEffect(() => {
    if (!state.savedAt) return;
    const stored = savePreferences(userId, prefs);
    setLocalSaveFailed(!stored);
    if (stored) onSaved(state.values, state.savedAt);
    // Chỉ chạy khi có lần lưu mới (`savedAt` đổi), không chạy lại khi các prop khác đổi.
  }, [state.savedAt]);

  /**
   * Tải ảnh mới (nếu có) lên bucket avatars rồi lưu tên, giới thiệu, ảnh qua api.
   * `false` khi lỗi (đã hiện thông báo). Không đổi gì thì bỏ qua, đỡ một lần gọi api.
   */
  async function persistIdentity(): Promise<boolean> {
    if (!identityChanged(identity, savedIdentity)) return true;
    let avatar: AvatarChange = { kind: 'keep' };
    if (identity.pendingAvatar) {
      const path = newImagePath(userId, 'jpg');
      const { error } = await supabaseBrowser()
        .storage.from(AVATAR_BUCKET)
        .upload(path, identity.pendingAvatar, { contentType: 'image/jpeg', upsert: false });
      if (error) {
        setIdentityError('Không tải được ảnh đại diện lên. Thử lại sau.');
        return false;
      }
      avatar = { kind: 'set', path };
    } else if (identity.removeAvatar) {
      avatar = { kind: 'remove' };
    }
    const result = await saveIdentity({
      displayName: identity.displayName,
      bio: identity.bio,
      avatar,
    });
    if (!result.ok) {
      setIdentityError(result.error);
      return false;
    }
    onIdentitySaved(result.profile);
    return true;
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    // Không dùng prop `action`: ảnh phải tải lên trước khi gọi action.
    e.preventDefault();
    if (saving || avatarBusy) return;
    const form = new FormData(e.currentTarget);
    setIdentityError(null);
    startSaving(async () => {
      // Tên/ảnh lỗi thì dừng, chưa lưu gì khác: sửa xong bấm Lưu lại một lần cho cả hai phần.
      if (!(await persistIdentity())) return;
      // Sau `await`, cập nhật phải được bọc lại trong transition (giới hạn của React 19).
      startSaving(() => formAction(form));
    });
  }

  const error = identityError ?? (saving ? null : state.error);

  return (
    <form onSubmit={onSubmit} className={styles.form} aria-busy={saving}>
      {error && (
        <p role="alert" className={styles.alert}>
          {error}
        </p>
      )}

      <IdentityFields value={identity} onChange={onIdentityChange} onBusyChange={setAvatarBusy} />

      <section className={styles.section} aria-labelledby="taste-heading">
        <div className={styles.sectionHead}>
          <h2 id="taste-heading" className={styles.sectionTitle}>
            Gu đi chơi
          </h2>
          <p className={styles.sectionHint}>Agent dùng phần này để chấm độ phù hợp của địa điểm.</p>
        </div>

        {/* React đặt lại form về giá trị mặc định sau mỗi action. Key theo lựa chọn action trả về
          để các ô được dựng lại với `defaultChecked` mới, kể cả khi lưu không thành. */}
        <div key={JSON.stringify(values)} className={styles.groups}>
          <InterestGroup selected={values.interests} />

          <div className={styles.pair}>
            <fieldset className={styles.group}>
              <legend className={styles.legend}>Nhịp đi</legend>
              <div className={styles.paceGrid}>
                {PACES.map((code) => (
                  <label key={code} className={styles.card}>
                    <input
                      type="radio"
                      name="pace"
                      value={code}
                      defaultChecked={values.pace === code}
                      className={styles.native}
                    />
                    <span className={styles.optionName}>{PACE_LABEL[code].name}</span>
                    <span className={styles.optionHint}>{PACE_LABEL[code].hint}</span>
                  </label>
                ))}
                <label className={`${styles.card} ${styles.none}`}>
                  <input
                    type="radio"
                    name="pace"
                    value=""
                    defaultChecked={!knownPace}
                    className={styles.native}
                  />
                  Chưa chọn
                </label>
              </div>
            </fieldset>

            <fieldset className={styles.group}>
              <legend className={styles.legend}>Mức chi thường cho một ngày</legend>
              <div className={styles.budgetGrid}>
                {DAILY_BUDGETS.map((code) => (
                  <label key={code} className={`${styles.card} ${styles.plain}`}>
                    <input
                      type="radio"
                      name="dailyBudget"
                      value={code}
                      defaultChecked={values.dailyBudget === code}
                      className={styles.native}
                    />
                    {DAILY_BUDGET_LABEL[code]}
                  </label>
                ))}
                <label className={`${styles.card} ${styles.none}`}>
                  <input
                    type="radio"
                    name="dailyBudget"
                    value=""
                    defaultChecked={!knownBudget}
                    className={styles.native}
                  />
                  Chưa chọn
                </label>
              </div>
            </fieldset>
          </div>

          <fieldset className={styles.group}>
            <legend className={styles.legend}>Thường rảnh vào</legend>
            <div className={styles.chips}>
              {FREE_TIMES.map((code) => (
                <Chip
                  key={code}
                  name="freeTimes"
                  value={code}
                  label={FREE_TIME_LABEL[code]}
                  defaultChecked={values.freeTimes.includes(code)}
                />
              ))}
            </div>
          </fieldset>
        </div>
      </section>

      <TravelPreferencesFields value={prefs} onChange={onPrefsChange} />

      {localSaveFailed && (
        <p role="alert" className={styles.alert}>
          Trình duyệt không cho lưu điểm đến và thói quen (có thể do chế độ riêng tư).
        </p>
      )}

      <div className={styles.footer}>
        <p className={styles.note}>
          Sở thích chỉ được gửi cho AI dưới dạng nhãn, không kèm tên hay email. Điểm đến và thói
          quen hiện chỉ lưu trên trình duyệt này.
        </p>
        <div className={styles.actions}>
          {onCancel && (
            <button type="button" onClick={onCancel} className={styles.cancel}>
              Huỷ
            </button>
          )}
          <SubmitButton pending={saving} disabled={avatarBusy} />
        </div>
      </div>
    </form>
  );
}

function InterestGroup({ selected }: { selected: string[] }) {
  const [count, setCount] = useState(
    () => INTERESTS.filter((code) => selected.includes(code)).length,
  );
  return (
    <fieldset
      className={styles.group}
      onChange={(e) => setCount(e.currentTarget.querySelectorAll('input:checked').length)}
    >
      <legend className={styles.legend}>
        Sở thích{' '}
        <span className={styles.legendHint}>
          · đã chọn {count}, nên chọn từ {SUGGESTED_INTERESTS}
        </span>
      </legend>
      <div className={styles.chips}>
        {INTERESTS.map((code) => (
          <Chip
            key={code}
            name="interests"
            value={code}
            label={interestLabel(code)}
            defaultChecked={selected.includes(code)}
          />
        ))}
      </div>
    </fieldset>
  );
}

function Chip({
  name,
  value,
  label,
  defaultChecked,
}: {
  name: string;
  value: string;
  label: string;
  defaultChecked: boolean;
}) {
  return (
    <label className={styles.chip}>
      <input
        type="checkbox"
        name={name}
        value={value}
        defaultChecked={defaultChecked}
        className={styles.native}
      />
      <svg
        aria-hidden="true"
        className={styles.check}
        width="16"
        height="16"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="m5 12.5 4.5 4.5L19 7.5" />
      </svg>
      {label}
    </label>
  );
}

/** Tên, giới thiệu hay ảnh trên form có khác bản đang lưu không. */
function identityChanged(draft: IdentityDraft, saved: PublicProfile): boolean {
  return (
    draft.pendingAvatar !== null ||
    (draft.removeAvatar && saved.avatarPath !== null) ||
    draft.displayName.trim() !== saved.displayName ||
    (draft.bio.trim() || null) !== saved.bio
  );
}

function SubmitButton({ pending, disabled }: { pending: boolean; disabled: boolean }) {
  return (
    <button type="submit" className={styles.submit} disabled={pending || disabled}>
      {pending ? 'Đang lưu…' : 'Lưu hồ sơ'}
    </button>
  );
}
