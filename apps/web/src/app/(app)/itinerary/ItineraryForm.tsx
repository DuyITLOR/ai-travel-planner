'use client';

import { INTERESTS } from '@atp/shared';
import { useId, useState } from 'react';
import { PinIcon } from '@/components/icons/PinIcon';
import { RainIcon } from '@/components/icons/RainIcon';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import {
  DAYS_MAX,
  INTERESTS_MAX,
  ORIGIN_MAX,
  PEOPLE_MAX,
  addDays,
  parseVnd,
  perPersonVnd,
  validate,
  weekdayName,
} from '@/lib/itinerary/request';
import { interestLabel } from '@/lib/profile/labels';
import { type GroupOption, groupFormValues } from '@/lib/trips/groups';
import { GroupChoice } from './GroupChoice';
import { GroupSummary } from './GroupSummary';
import styles from './itinerary.module.css';

export type RainDay = { day: string; rainProbabilityMax: number };

/** Những gì người dùng nhập ở bước 1; wizard giữ lại để "Sửa yêu cầu" mở lại đúng như cũ. */
export type FormValues = {
  /** Ngày đầu tiên của chuyến. */
  day: string;
  /** Số ngày liền nhau, 1 tới 7; mọi ngày dùng chung khung giờ. */
  days: number;
  start: string;
  end: string;
  origin: string;
  who: 'solo' | 'group';
  /** Số người khi đi nhóm (2 tới 20). */
  groupSize: number;
  budgetTotalVnd: number;
  /** Khi đi nhóm: mức trần thấp nhất mà một thành viên đặt cho mình; 0 là không ai đặt. */
  lowestCapVnd: number;
  /** Mã sở thích đã chọn (bộ tag của hồ sơ du lịch). */
  interests: string[];
  /** Để Agent lập, hay tự xếp tay (màn xếp thủ công). */
  mode: 'agent' | 'manual';
};

export const peopleOf = (v: FormValues) => (v.who === 'solo' ? 1 : v.groupSize);

const money = new Intl.NumberFormat('vi-VN');

/**
 * Bước 1 (artboard W07 "Tạo lịch trình"): ngày, giờ, điểm xuất phát, ai đi, tổng tiền, sở thích.
 * Thay cho lời nhắn tự do của trang chat; wizard viết các ô này thành tin gửi Agent. Artboard lấy
 * sở thích từ hồ sơ; ở đây chọn ngay trong form (hồ sơ chọn sẵn) vì thiếu thì Agent hỏi lại.
 */
export function ItineraryForm({
  today,
  rainDays,
  initial,
  groups,
  tripId,
  onTripChange,
  onSubmit,
}: {
  today: string;
  rainDays: RainDay[];
  initial: FormValues;
  /** Các nhóm của người dùng, cho ô "Lập cho". */
  groups: GroupOption[];
  /** Nhóm đang chọn: số người và tiền lấy từ nhóm, lịch lưu vào nhóm. */
  tripId: string | null;
  onTripChange: (tripId: string | null) => void;
  onSubmit: (values: FormValues) => void;
}) {
  const ids = useId();
  const f = (name: string) => `${ids}-${name}`;
  const [v, setV] = useState<FormValues>(initial);
  const [submitted, setSubmitted] = useState(false);
  const set = (patch: Partial<FormValues>) => setV((prev) => ({ ...prev, ...patch }));
  const group = groups.find((g) => g.id === tripId) ?? null;
  function pickGroup(id: string | null) {
    onTripChange(id);
    const chosen = groups.find((g) => g.id === id);
    if (chosen) set(groupFormValues(chosen));
    // Về "Tự nhập": bỏ mức chi thấp nhất của nhóm, không thì nó vẫn ràng lịch mà không ô nào hiện.
    else if (group) set({ lowestCapVnd: 0 });
  }

  // Mã lạ từ hồ sơ (contract cho phép thêm tag) vẫn hiện để bỏ chọn được.
  const options = [...INTERESTS, ...v.interests.filter((i) => !INTERESTS.some((k) => k === i))];
  const toggleInterest = (code: string) =>
    set({
      interests: v.interests.includes(code)
        ? v.interests.filter((i) => i !== code)
        : [...v.interests, code],
    });

  const people = peopleOf(v);
  const each = perPersonVnd(v.budgetTotalVnd, people);
  // Mức mỗi người thật sự: phần chia đều, nhưng không quá cap thấp nhất của một thành viên.
  const ceiling = v.who === 'group' && v.lowestCapVnd > 0 ? Math.min(each, v.lowestCapVnd) : each;
  const dayName = weekdayName(v.day);
  const multi = v.days > 1;
  const lastDay = addDays(v.day, v.days - 1);
  const lastName = weekdayName(lastDay);
  const range = Array.from({ length: v.days }, (_, i) => addDays(v.day, i));
  // Ngày mưa nhiều nhất trong chuyến, trong các ngày có dự báo.
  const rain = rainDays
    .filter((r) => range.includes(r.day))
    .sort((a, b) => b.rainProbabilityMax - a.rainProbabilityMax)[0];
  const errors = validate(
    {
      day: v.day,
      start: v.start,
      end: v.end,
      origin: v.origin,
      people,
      budgetTotalVnd: v.budgetTotalVnd,
      interests: v.interests,
      trip: { dayIndex: 0, dayCount: v.days, avoid: [] },
    },
    today,
  );
  // Tự xếp tay không cần sở thích: không có Agent nào đọc chúng để chọn điểm.
  if (v.mode === 'manual') delete errors.interests;
  const valid = Object.keys(errors).length === 0;
  // Lỗi giờ hiện ngay vì dễ gõ nhầm; các lỗi khác chờ tới lần bấm gửi đầu tiên.
  const shown = (field: string) =>
    submitted || (field === 'end' && v.start && v.end) ? errors[field] : undefined;
  const fieldError = (field: string) => {
    const message = shown(field);
    return message ? (
      <span id={f(`${field}-error`)} className={styles.error}>
        {message}
      </span>
    ) : null;
  };
  const invalid = (field: string) =>
    shown(field) ? { 'aria-invalid': true, 'aria-describedby': f(`${field}-error`) } : {};

  const submitLabel =
    v.mode === 'manual' ? (
      'Bắt đầu xếp lịch'
    ) : (
      <>
        <SparkleIcon size={18} />
        Bắt đầu với Agent
      </>
    );

  return (
    <div className={styles.layout}>
      <form
        id={f('form')}
        className={styles.card}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          setSubmitted(true);
          if (valid) onSubmit(v);
        }}
      >
        <GroupChoice groups={groups} value={tripId} onChange={pickGroup} name={f('for')} />
        <div className={styles.row3}>
          <div className={styles.field}>
            <label htmlFor={f('day')} className={styles.label}>
              {multi ? 'Ngày đầu' : 'Ngày đi'}
            </label>
            <input
              id={f('day')}
              type="date"
              className={styles.input}
              value={v.day}
              min={today}
              onChange={(e) => set({ day: e.target.value })}
              {...invalid('day')}
            />
            {fieldError('day') ?? (dayName && <span className={styles.help}>{dayName}</span>)}
          </div>
          <div className={styles.field}>
            <label htmlFor={f('start')} className={styles.label}>
              Bắt đầu
            </label>
            <input
              id={f('start')}
              type="time"
              className={styles.input}
              value={v.start}
              onChange={(e) => set({ start: e.target.value })}
              {...invalid('start')}
            />
            {fieldError('start')}
          </div>
          <div className={styles.field}>
            <label htmlFor={f('end')} className={styles.label}>
              Kết thúc
            </label>
            <input
              id={f('end')}
              type="time"
              className={styles.input}
              value={v.end}
              onChange={(e) => set({ end: e.target.value })}
              {...invalid('end')}
            />
            {fieldError('end')}
          </div>
        </div>

        <div className={styles.field}>
          <label htmlFor={f('days')} className={styles.label}>
            Số ngày
          </label>
          <select
            id={f('days')}
            className={styles.input}
            value={v.days}
            aria-describedby={f('days-help')}
            onChange={(e) => set({ days: Number(e.target.value) })}
          >
            {Array.from({ length: DAYS_MAX }, (_, i) => i + 1).map((n) => (
              <option key={n} value={n}>
                {n === 1 ? '1 ngày' : `${n} ngày liền nhau`}
              </option>
            ))}
          </select>
          <span id={f('days-help')} className={styles.help}>
            {multi
              ? `Từ ${dayName ?? ''} ${v.day} tới ${lastName ?? ''} ${lastDay}, mỗi ngày ${v.start}–${v.end}. ${
                  v.mode === 'agent'
                    ? 'Agent lập từng ngày một: bạn chọn điểm và xem lại từng ngày, điểm đã đi không lặp lại.'
                    : 'Bạn xếp từng ngày trong cùng một lịch.'
                }`
              : 'Đi nhiều ngày thì Agent lập từng ngày một, tiền là tổng cả chuyến.'}
          </span>
        </div>

        <div className={styles.field}>
          <label htmlFor={f('origin')} className={styles.label}>
            Điểm xuất phát
          </label>
          <div className={styles.inputIcon}>
            <PinIcon size={18} />
            <input
              id={f('origin')}
              type="text"
              className={styles.input}
              placeholder="Ví dụ: 227 Nguyễn Văn Cừ, Quận 5"
              value={v.origin}
              maxLength={ORIGIN_MAX}
              autoComplete="street-address"
              aria-describedby={f('origin-help')}
              onChange={(e) => set({ origin: e.target.value })}
            />
          </div>
          <span id={f('origin-help')} className={styles.help}>
            Không bắt buộc. Agent đọc địa chỉ này như một gợi ý về khu vực.
          </span>
        </div>

        {group ? (
          <div className={styles.field}>
            <GroupSummary group={group} multi={multi} />
            {fieldError('budget') ?? (
              <span className={styles.help}>
                Lấy từ nhóm. Đổi tổng ngân sách hay mức chi ở trang nhóm.
              </span>
            )}
          </div>
        ) : (
          <div className={styles.row2}>
            <fieldset className={styles.fieldset}>
              <legend className={styles.label}>Ai đi?</legend>
              <div className={styles.segment}>
                <button
                  type="button"
                  aria-pressed={v.who === 'solo'}
                  onClick={() => set({ who: 'solo' })}
                >
                  Một mình
                </button>
                <button
                  type="button"
                  aria-pressed={v.who === 'group'}
                  onClick={() => set({ who: 'group' })}
                >
                  Cả nhóm
                </button>
              </div>
              {v.who === 'group' && (
                <div className={styles.field}>
                  <label htmlFor={f('people')} className={styles.help}>
                    Số người (kể cả bạn)
                  </label>
                  <input
                    id={f('people')}
                    type="number"
                    inputMode="numeric"
                    className={styles.input}
                    min={2}
                    max={PEOPLE_MAX}
                    step={1}
                    value={Number.isFinite(v.groupSize) ? v.groupSize : ''}
                    onChange={(e) => set({ groupSize: e.target.valueAsNumber })}
                    {...invalid('people')}
                  />
                  {fieldError('people')}
                </div>
              )}
            </fieldset>

            <div className={styles.field}>
              <label htmlFor={f('budget')} className={styles.label}>
                {v.who === 'group'
                  ? `Tổng tiền nhóm cho ${multi ? 'cả chuyến' : 'ngày này'}`
                  : `Tiền cho ${multi ? 'cả chuyến' : 'ngày này'}`}
              </label>
              <div className={styles.inputSuffix}>
                <input
                  id={f('budget')}
                  type="text"
                  inputMode="numeric"
                  className={styles.input}
                  placeholder={v.who === 'group' ? '2.000.000' : '500.000'}
                  value={v.budgetTotalVnd > 0 ? money.format(v.budgetTotalVnd) : ''}
                  onChange={(e) => set({ budgetTotalVnd: parseVnd(e.target.value) })}
                  {...invalid('budget')}
                />
                <span aria-hidden="true">đ</span>
              </div>
              {fieldError('budget') ??
                (each > 0 && people > 1 ? (
                  <span className={styles.help}>
                    Mỗi người tối đa <strong>{money.format(each)}đ</strong>
                    {multi ? ` cho cả ${v.days} ngày` : ''}, chia đều cho {people} người.
                  </span>
                ) : each > 0 && multi ? (
                  <span className={styles.help}>
                    Cho cả {v.days} ngày. Agent chia đều phần còn lại cho các ngày chưa lập.
                  </span>
                ) : null)}
            </div>

            {v.who === 'group' && (
              <div className={styles.field}>
                <label htmlFor={f('cap')} className={styles.label}>
                  Mức trần thấp nhất của một thành viên{multi ? ' (cả chuyến)' : ''}
                </label>
                <div className={styles.inputSuffix}>
                  <input
                    id={f('cap')}
                    type="text"
                    inputMode="numeric"
                    className={styles.input}
                    placeholder="Không bắt buộc"
                    value={v.lowestCapVnd > 0 ? money.format(v.lowestCapVnd) : ''}
                    onChange={(e) => set({ lowestCapVnd: parseVnd(e.target.value) })}
                    aria-describedby={f('cap-help')}
                  />
                  <span aria-hidden="true">đ</span>
                </div>
                <span id={f('cap-help')} className={styles.help}>
                  Ai đó chỉ chi được ít hơn phần chia đều thì nhập số của người đó: lịch sẽ không
                  vượt mức này cho mỗi người.
                </span>
              </div>
            )}
          </div>
        )}

        <fieldset
          className={styles.fieldset}
          aria-describedby={shown('interests') ? f('interests-error') : undefined}
        >
          <legend className={styles.label}>Sở thích cho {multi ? 'chuyến này' : 'ngày này'}</legend>
          <div className={styles.chips}>
            {options.map((code) => (
              <button
                key={code}
                type="button"
                className={styles.chip}
                aria-pressed={v.interests.includes(code)}
                onClick={() => toggleInterest(code)}
              >
                {interestLabel(code)}
              </button>
            ))}
          </div>
          {fieldError('interests') ?? (
            <span className={styles.help}>
              Đã chọn {v.interests.length}/{INTERESTS_MAX}. Hồ sơ du lịch của bạn được chọn sẵn.
            </span>
          )}
        </fieldset>

        <fieldset className={styles.fieldset}>
          <legend className={styles.label}>Cách lập</legend>
          <div className={styles.modes}>
            <label className={styles.mode}>
              <input
                type="radio"
                name="mode"
                value="agent"
                checked={v.mode === 'agent'}
                onChange={() => set({ mode: 'agent' })}
              />
              <span>
                <strong>
                  Để Agent lập <em className={styles.badge}>Khuyên dùng</em>
                </strong>
                <span>Khoảng 1–2 phút. Bạn xác nhận 2 lần: chọn điểm, rồi xem lại lịch.</span>
              </span>
            </label>
            <label className={styles.mode}>
              <input
                type="radio"
                name="mode"
                value="manual"
                checked={v.mode === 'manual'}
                onChange={() => set({ mode: 'manual' })}
              />
              <span>
                <strong>Tự lập thủ công</strong>
                <span>Tự chọn điểm, giờ và món. Vẫn được kiểm tra luật trước khi lưu.</span>
              </span>
            </label>
          </div>
        </fieldset>

        {/* Nút gửi nằm ở cột phải trên màn rộng; bản này hiện khi cột phải xuống dưới. */}
        <button type="submit" className={`${styles.submit} ${styles.submitInline}`}>
          {submitLabel}
        </button>
      </form>

      <aside className={styles.aside}>
        <section className={styles.panel} aria-labelledby={f('summary')}>
          <h2 id={f('summary')} className={styles.panelTitle}>
            {v.mode === 'manual' ? 'Lịch sẽ được kiểm tra' : 'Agent sẽ tính đến'}
          </h2>
          {rain && (
            <p className={styles.rainNote}>
              <RainIcon size={18} />
              Dự báo mưa {rain.rainProbabilityMax}% {multi ? `ngày ${rain.day}` : 'ngày này'}. Nên
              ưu tiên điểm trong nhà khi chọn điểm.
            </p>
          )}
          <ul className={styles.plainList}>
            {v.mode === 'agent' && (
              <li>
                {v.interests.length > 0
                  ? `Sở thích: ${v.interests.map(interestLabel).join(', ')}`
                  : 'Sở thích bạn chọn ở form'}
              </li>
            )}
            <li>
              Giờ mở cửa{' '}
              {multi
                ? `của từng ngày trong ${v.days} ngày`
                : dayName
                  ? `của ${dayName}`
                  : 'trong ngày'}
            </li>
            <li>Thời gian đi xe máy giữa các điểm</li>
            {each > 0 && (
              <li>
                Trần chi {money.format(ceiling)}đ mỗi người{multi ? ` cho cả ${v.days} ngày` : ''}
              </li>
            )}
            {multi && v.mode === 'agent' && <li>Không lặp lại điểm đã đi ở các ngày trước</li>}
          </ul>
        </section>
        <button type="submit" form={f('form')} className={`${styles.submit} ${styles.submitAside}`}>
          {submitLabel}
        </button>
        <p className={styles.footNote}>Chưa có gì được lưu cho tới khi bạn bấm Lưu lịch.</p>
      </aside>
    </div>
  );
}
