import { DAILY_BUDGETS, FREE_TIMES, INTERESTS, PACES } from '@atp/shared';
import type { ReactNode } from 'react';
import {
  DAILY_BUDGET_LABEL,
  FREE_TIME_LABEL,
  PACE_LABEL,
  interestLabel,
} from '@/lib/profile/labels';
import {
  COMPANION_LABEL,
  PLACE_TYPE_LABEL,
  SETTING_LABEL,
  START_TIME_LABEL,
  TRANSPORT_LABEL,
  type TravelPreferences,
} from '@/lib/profile/preferences';
import type { TravelProfileValues } from './actions';
import { Avatar } from './Avatar';
import styles from './travel.module.css';

// Trang hồ sơ (chế độ xem): hiện những gì đã lưu, nút "Cập nhật hồ sơ" mở lại form.

function known<T extends string>(list: readonly T[], code: string | null): T | null {
  return list.includes(code as T) ? (code as T) : null;
}

export function TravelProfileView({
  email,
  name,
  bio,
  avatarSrc,
  values,
  prefs,
  justSaved,
  onEdit,
}: {
  email: string | null;
  name: string;
  bio: string | null;
  avatarSrc: string | null;
  values: TravelProfileValues;
  prefs: TravelPreferences;
  justSaved: boolean;
  onEdit: () => void;
}) {
  const pace = known(PACES, values.pace);
  const budget = known(DAILY_BUDGETS, values.dailyBudget);
  const interests = INTERESTS.filter((c) => values.interests.includes(c));
  const freeTimes = FREE_TIMES.filter((c) => values.freeTimes.includes(c));

  return (
    <div className={styles.view}>
      <header className={styles.profileHead}>
        <Avatar src={avatarSrc} name={name} size="large" />
        <div className={styles.profileWho}>
          <span className={styles.eyebrow}>Hồ sơ du lịch</span>
          <h1 className={styles.profileName}>{name}</h1>
          {bio && <p className={styles.bio}>{bio}</p>}
          {email && <p className={styles.profileMeta}>{email}</p>}
        </div>
        <button type="button" onClick={onEdit} className={styles.editButton}>
          <svg
            aria-hidden="true"
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <path d="M12 20h9" />
            <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" />
          </svg>
          Cập nhật hồ sơ
        </button>
      </header>

      {justSaved && (
        <p role="status" className={styles.success}>
          Đã lưu hồ sơ. Agent sẽ dùng các lựa chọn này cho lần lập lịch tiếp theo.
        </p>
      )}

      <ViewSection title="Gu đi chơi">
        <Row label="Sở thích">
          <Tags items={interests.map(interestLabel)} />
        </Row>
        <Row label="Nhịp đi">
          <Value text={pace && `${PACE_LABEL[pace].name} · ${PACE_LABEL[pace].hint}`} />
        </Row>
        <Row label="Mức chi một ngày">
          <Value text={budget && DAILY_BUDGET_LABEL[budget]} />
        </Row>
        <Row label="Thường rảnh vào">
          <Tags items={freeTimes.map((c) => FREE_TIME_LABEL[c])} />
        </Row>
      </ViewSection>

      <ViewSection title="Điểm đến ưa thích">
        <Row label="Loại địa điểm">
          <Tags items={prefs.placeTypes.map((c) => PLACE_TYPE_LABEL[c])} />
        </Row>
        <Row label="Không gian">
          <Value text={prefs.setting && SETTING_LABEL[prefs.setting].name} />
        </Row>
        <Row label="Thường xuất phát từ">
          <Value text={prefs.startArea} />
        </Row>
      </ViewSection>

      <ViewSection title="Thói quen đi chơi">
        <Row label="Hay bắt đầu đi lúc">
          <Value
            text={
              prefs.startTime &&
              `${START_TIME_LABEL[prefs.startTime].name} · ${START_TIME_LABEL[prefs.startTime].hint}`
            }
          />
        </Row>
        <Row label="Đi giữa hai điểm tối đa">
          <Value text={prefs.maxTravelMinutes === null ? null : `${prefs.maxTravelMinutes} phút`} />
        </Row>
        <Row label="Phương tiện">
          <Value text={prefs.transport && TRANSPORT_LABEL[prefs.transport]} />
        </Row>
        <Row label="Thường đi cùng">
          <Value text={prefs.companions && COMPANION_LABEL[prefs.companions]} />
        </Row>
      </ViewSection>

      <p className={styles.note}>
        Sở thích chỉ được gửi cho AI dưới dạng nhãn, không kèm tên hay email. Điểm đến và thói quen
        hiện chỉ lưu trên trình duyệt này.
      </p>
    </div>
  );
}

function ViewSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className={styles.viewSection}>
      <h2 className={styles.sectionTitle}>{title}</h2>
      <dl className={styles.rows}>{children}</dl>
    </section>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={styles.row}>
      <dt className={styles.rowLabel}>{label}</dt>
      <dd className={styles.rowValue}>{children}</dd>
    </div>
  );
}

function Value({ text }: { text: string | null }) {
  return text ? <span>{text}</span> : <span className={styles.empty}>Chưa chọn</span>;
}

function Tags({ items }: { items: string[] }) {
  if (items.length === 0) return <span className={styles.empty}>Chưa chọn</span>;
  return (
    <ul className={styles.tags}>
      {items.map((item) => (
        <li key={item} className={styles.tag}>
          {item}
        </li>
      ))}
    </ul>
  );
}
