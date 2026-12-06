'use client';

import type { ReactNode } from 'react';
import {
  COMPANIONS,
  COMPANION_LABEL,
  MAX_TRAVEL_MINUTES,
  PLACE_TYPES,
  PLACE_TYPE_LABEL,
  SETTINGS,
  SETTING_LABEL,
  START_AREAS,
  START_TIMES,
  START_TIME_LABEL,
  TRANSPORTS,
  TRANSPORT_LABEL,
  type TravelPreferences,
} from '@/lib/profile/preferences';
import styles from './travel.module.css';

// Hai khối "Điểm đến ưa thích" và "Thói quen đi chơi". Ô chọn ở đây có điều khiển (controlled)
// và tên bắt đầu bằng `pref-`: server action không đọc chúng, giá trị được lưu vào localStorage
// khi bấm "Lưu hồ sơ" (lib/profile/preferences.ts).

type Props = {
  value: TravelPreferences;
  onChange: (next: TravelPreferences) => void;
};

export function TravelPreferencesFields({ value, onChange }: Props) {
  const set = <K extends keyof TravelPreferences>(key: K, v: TravelPreferences[K]) =>
    onChange({ ...value, [key]: v });

  const togglePlaceType = (code: (typeof PLACE_TYPES)[number], on: boolean) =>
    set(
      'placeTypes',
      PLACE_TYPES.filter((c) => (c === code ? on : value.placeTypes.includes(c))),
    );

  return (
    <>
      <section className={styles.section} aria-labelledby="pref-destination">
        <SectionHeading id="pref-destination" title="Điểm đến ưa thích">
          Loại chỗ bạn muốn ghé, không gian và nơi bạn hay xuất phát.
        </SectionHeading>

        <fieldset className={styles.group}>
          <legend className={styles.legend}>
            Loại địa điểm{' '}
            <span className={styles.legendHint}>· đã chọn {value.placeTypes.length}</span>
          </legend>
          <div className={styles.chips}>
            {PLACE_TYPES.map((code) => (
              <label key={code} className={styles.chip}>
                <input
                  type="checkbox"
                  name="pref-placeTypes"
                  value={code}
                  checked={value.placeTypes.includes(code)}
                  onChange={(e) => togglePlaceType(code, e.currentTarget.checked)}
                  className={styles.native}
                />
                <CheckIcon />
                {PLACE_TYPE_LABEL[code]}
              </label>
            ))}
          </div>
        </fieldset>

        <div className={styles.pair}>
          <fieldset className={styles.group}>
            <legend className={styles.legend}>Không gian</legend>
            <div className={styles.paceGrid}>
              {SETTINGS.map((code) => (
                <RadioCard
                  key={code}
                  name="pref-setting"
                  checked={value.setting === code}
                  onSelect={() => set('setting', code)}
                  title={SETTING_LABEL[code].name}
                  hint={SETTING_LABEL[code].hint}
                />
              ))}
              <NoneCard
                name="pref-setting"
                checked={value.setting === null}
                onSelect={() => set('setting', null)}
              />
            </div>
          </fieldset>

          <fieldset className={styles.group}>
            <legend className={styles.legend}>Thường xuất phát từ</legend>
            <label className={styles.selectWrap}>
              <span className={styles.srOnly}>Quận thường xuất phát</span>
              <select
                name="pref-startArea"
                value={value.startArea ?? ''}
                onChange={(e) => {
                  const v = e.currentTarget.value;
                  set('startArea', START_AREAS.find((a) => a === v) ?? null);
                }}
                className={styles.select}
              >
                <option value="">Chưa chọn</option>
                {START_AREAS.map((area) => (
                  <option key={area} value={area}>
                    {area}
                  </option>
                ))}
              </select>
            </label>
            <p className={styles.fieldHint}>Agent ưu tiên các điểm gần khu này.</p>
          </fieldset>
        </div>
      </section>

      <section className={styles.section} aria-labelledby="pref-habits">
        <SectionHeading id="pref-habits" title="Thói quen đi chơi">
          Giờ bắt đầu, cách di chuyển và bạn thường đi cùng ai.
        </SectionHeading>

        <div className={styles.pair}>
          <fieldset className={styles.group}>
            <legend className={styles.legend}>Hay bắt đầu đi lúc</legend>
            <div className={styles.budgetGrid}>
              {START_TIMES.map((code) => (
                <RadioCard
                  key={code}
                  name="pref-startTime"
                  checked={value.startTime === code}
                  onSelect={() => set('startTime', code)}
                  title={START_TIME_LABEL[code].name}
                  hint={START_TIME_LABEL[code].hint}
                />
              ))}
              <NoneCard
                name="pref-startTime"
                checked={value.startTime === null}
                onSelect={() => set('startTime', null)}
              />
            </div>
          </fieldset>

          <fieldset className={styles.group}>
            <legend className={styles.legend}>Đi giữa hai điểm tối đa</legend>
            <div className={styles.budgetGrid}>
              {MAX_TRAVEL_MINUTES.map((m) => (
                <RadioCard
                  key={m}
                  name="pref-maxTravel"
                  checked={value.maxTravelMinutes === m}
                  onSelect={() => set('maxTravelMinutes', m)}
                  title={`${m} phút`}
                  plain
                />
              ))}
              <RadioCard
                name="pref-maxTravel"
                checked={value.maxTravelMinutes === null}
                onSelect={() => set('maxTravelMinutes', null)}
                title="Không giới hạn"
                plain
              />
            </div>
          </fieldset>
        </div>

        <div className={styles.pair}>
          <fieldset className={styles.group}>
            <legend className={styles.legend}>Phương tiện</legend>
            <div className={styles.chips}>
              {TRANSPORTS.map((code) => (
                <RadioChip
                  key={code}
                  name="pref-transport"
                  checked={value.transport === code}
                  onSelect={() => set('transport', value.transport === code ? null : code)}
                  label={TRANSPORT_LABEL[code]}
                />
              ))}
            </div>
          </fieldset>

          <fieldset className={styles.group}>
            <legend className={styles.legend}>Thường đi cùng</legend>
            <div className={styles.chips}>
              {COMPANIONS.map((code) => (
                <RadioChip
                  key={code}
                  name="pref-companions"
                  checked={value.companions === code}
                  onSelect={() => set('companions', value.companions === code ? null : code)}
                  label={COMPANION_LABEL[code]}
                />
              ))}
            </div>
          </fieldset>
        </div>
      </section>
    </>
  );
}

function SectionHeading({
  id,
  title,
  children,
}: {
  id: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <div className={styles.sectionHead}>
      <h2 id={id} className={styles.sectionTitle}>
        {title}
      </h2>
      <p className={styles.sectionHint}>{children}</p>
    </div>
  );
}

function RadioCard({
  name,
  checked,
  onSelect,
  title,
  hint,
  plain = false,
}: {
  name: string;
  checked: boolean;
  onSelect: () => void;
  title: string;
  hint?: string;
  plain?: boolean;
}) {
  return (
    <label className={plain ? `${styles.card} ${styles.plain}` : styles.card}>
      <input
        type="radio"
        name={name}
        checked={checked}
        onChange={onSelect}
        className={styles.native}
      />
      {plain ? (
        title
      ) : (
        <>
          <span className={styles.optionName}>{title}</span>
          {hint && <span className={styles.optionHint}>{hint}</span>}
        </>
      )}
    </label>
  );
}

function NoneCard({
  name,
  checked,
  onSelect,
}: {
  name: string;
  checked: boolean;
  onSelect: () => void;
}) {
  return (
    <label className={`${styles.card} ${styles.none}`}>
      <input
        type="radio"
        name={name}
        checked={checked}
        onChange={onSelect}
        className={styles.native}
      />
      Chưa chọn
    </label>
  );
}

/**
 * Chọn một trong nhóm, bấm lại vào ô đang chọn để bỏ chọn. Dùng checkbox (không phải radio) để
 * bấm lại được; `role="radio"` để trình đọc màn hình vẫn đọc là nhóm chọn một.
 */
function RadioChip({
  name,
  checked,
  onSelect,
  label,
}: {
  name: string;
  checked: boolean;
  onSelect: () => void;
  label: string;
}) {
  return (
    <label className={styles.chip}>
      <input
        type="checkbox"
        role="radio"
        aria-checked={checked}
        name={name}
        checked={checked}
        onChange={onSelect}
        className={styles.native}
      />
      <CheckIcon />
      {label}
    </label>
  );
}

function CheckIcon() {
  return (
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
  );
}
