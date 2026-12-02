'use client';

import { DAILY_BUDGETS, FREE_TIMES, INTERESTS, PACES } from '@atp/shared';
import { useActionState, useState } from 'react';
import { useFormStatus } from 'react-dom';
import {
  DAILY_BUDGET_LABEL,
  FREE_TIME_LABEL,
  PACE_LABEL,
  interestLabel,
} from '@/lib/profile/labels';
import {
  type TravelProfileFormState,
  type TravelProfileValues,
  saveTravelProfile,
} from './actions';
import styles from './travel.module.css';

/** Nên chọn ít nhất chừng này sở thích để gợi ý có ý nghĩa. Chỉ là lời khuyên. */
const SUGGESTED_INTERESTS = 3;

const savedTime = new Intl.DateTimeFormat('vi-VN', {
  hour: '2-digit',
  minute: '2-digit',
  timeZone: 'Asia/Ho_Chi_Minh',
});

export function TravelProfileForm({ initial }: { initial: TravelProfileValues }) {
  const [state, formAction] = useActionState<TravelProfileFormState, FormData>(saveTravelProfile, {
    values: initial,
  });
  const { values } = state;
  const knownPace = (PACES as readonly string[]).includes(values.pace ?? '');
  const knownBudget = (DAILY_BUDGETS as readonly string[]).includes(values.dailyBudget ?? '');

  return (
    <form action={formAction} className={styles.form}>
      {state.error && (
        <p role="alert" className={styles.alert}>
          {state.error}
        </p>
      )}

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

      <div className={styles.footer}>
        <p className={styles.note}>
          Sở thích chỉ được gửi cho AI dưới dạng nhãn, không kèm tên hay email.
        </p>
        <div className={styles.actions}>
          <p role="status" className={styles.saved}>
            {state.savedAt ? `Đã lưu lúc ${savedTime.format(state.savedAt)}.` : ''}
          </p>
          <SubmitButton />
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

function SubmitButton() {
  const { pending } = useFormStatus();
  return (
    <button type="submit" className={styles.submit} disabled={pending}>
      {pending ? 'Đang lưu…' : 'Lưu hồ sơ'}
    </button>
  );
}
