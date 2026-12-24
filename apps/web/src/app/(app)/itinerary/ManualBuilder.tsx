'use client';

import {
  ITINERARY_DAYS_MAX,
  ITINERARY_NOTE_MAX,
  ITINERARY_QUANTITY_MAX,
  ITINERARY_STOPS_MAX,
  ITINERARY_TITLE_MAX,
  type Itinerary,
  type ItineraryCheck,
  type ItinerarySource,
  type TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { ClockIcon } from '@/components/icons/ClockIcon';
import { PinIcon } from '@/components/icons/PinIcon';
import { PlusIcon } from '@/components/icons/PlusIcon';
import { RouteIcon } from '@/components/icons/RouteIcon';
import { ApiProblem } from '@/lib/api';
import { SIGN_IN_PATH, tripPath } from '@/lib/auth/routes';
import { checkItinerary, createItinerary, replaceItinerary } from '@/lib/itinerary/api';
import { type PlanSessionTracker, conflictMessage, conflictOf } from '@/lib/itinerary/editing';
import { type Failure, describeFailure } from '@/lib/itinerary/failure';
import type { ManualDraft } from '@/lib/itinerary/manualDraft';
import { SaveKeys } from '@/lib/itinerary/saveKey';
import {
  type DraftStop,
  type PlannerPlace,
  addStop,
  canAddStop,
  findPlaces,
  itemError,
  quantityOf,
  openingLine,
  requestErrors,
  setQuantity,
  sortStops,
  stopError,
  stopsWithoutItem,
  toDayInputs,
} from '@/lib/itinerary/manual';
import { PEOPLE_MAX, addDays, groupRequest, parseVnd, weekdayName } from '@/lib/itinerary/request';
import { checkedRulesLine } from '@/lib/itinerary/ruleWarnings';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import type { GroupOption } from '@/lib/trips/groups';
import { GroupChoice } from './GroupChoice';
import { GroupSummary } from './GroupSummary';
import styles from './itinerary.module.css';
import { RuleWarnings } from './RuleWarnings';
import { SaveTarget } from './SaveTarget';
import { CostPanel, vnd } from './ScheduleTimeline';

const money = new Intl.NumberFormat('vi-VN');
/** Số địa điểm hiện mỗi lần trong danh sách thêm điểm. */
const PAGE = 8;
/** Chờ người dùng ngừng sửa chừng này rồi mới hỏi api kiểm tra. */
const CHECK_DELAY_MS = 400;

/** Luật về tiền (docs/contract/itineraries.md 3.2): sửa bằng mức tiền ở bước trước. */
const MONEY_RULES = new Set(['over-budget', 'over-group-budget']);

export type BuilderInitial = {
  title: string;
  origin: string | null;
  /** `day` là ngày đầu; mức tiền là cho cả chuyến. */
  request: TripRequest;
  /** Các điểm của từng ngày, 1 tới 7 ngày; ngày thứ `d` là `request.day` cộng `d` ngày. */
  days: DraftStop[][];
  /** Ngày mở sẵn, từ 0. */
  activeDay?: number;
};

/** "12/12" của một ngày `YYYY-MM-DD`. */
const shortDate = (day: string) => `${day.slice(8, 10)}/${day.slice(5, 7)}`;

/**
 * Xếp lịch thủ công: người dùng tự chọn điểm, giờ, món và ghi chú. Sau mỗi lần sửa, bản nháp được
 * gửi tới `POST /itineraries/check` (docs/contract/itineraries.md 4.1) để lấy tên, giá, thời gian
 * đi lại và các luật đang vướng; "Lưu lịch" gọi `POST /itineraries`, hoặc `PUT` khi đang sửa một
 * lịch đã lưu. Dùng cho lịch mới, lịch Agent vừa dựng và lịch đã lưu.
 */
export function ManualBuilder({
  places,
  initial,
  itineraryId,
  source,
  conversationId,
  groups,
  tripId,
  backLabel,
  onBack,
  onSaved,
  onDraftChange,
  backHint,
  version,
  session,
  lockTarget = false,
  onConflictView,
}: {
  places: PlannerPlace[];
  initial: BuilderInitial;
  /** Có thì lưu đè lịch này (`PUT`), không thì tạo lịch mới (`POST`). */
  itineraryId?: string;
  source: ItinerarySource;
  conversationId: string | null;
  /** Các nhóm của người dùng, cho ô "Lập cho". */
  groups: GroupOption[];
  /** Nhóm chọn sẵn: nhóm của lịch đang sửa, hay nhóm đã chọn ở bước trước. */
  tripId: string | null;
  backLabel: string;
  onBack: () => void;
  onSaved: (itinerary: Itinerary) => void;
  /** Gọi sau mỗi lần sửa, để wizard giữ lịch đang xếp khi quay lại bước trước. */
  onDraftChange?: (draft: ManualDraft) => void;
  /** Có thì nhắc dưới lỗi tiền: bấm nút lùi để đổi mức tiền, lịch đang xếp được giữ. */
  backHint?: string;
  /** Lịch đang sửa: phiên bản đã đọc, gửi kèm `PUT` (itineraries.md 4.5). */
  version?: number;
  /** Phiên lập lịch của màn tạo lịch mới: đếm lần sửa, lần kiểm tra và lần lưu (3.2). */
  session?: PlanSessionTracker;
  /** Thành viên sửa lịch của người khác: không đổi được nhóm của lịch (4.5). */
  lockTarget?: boolean;
  /** Có người lưu bản mới trong lúc sửa và người dùng chọn xem bản đó. */
  onConflictView?: (current: Itinerary) => void;
}) {
  const withoutGroupFields = ({
    groupBudgetVnd: _total,
    memberCapsVnd: _caps,
    ...solo
  }: TripRequest): TripRequest => solo;
  const ids = useId();
  const f = (name: string) => `${ids}-${name}`;
  const [title, setTitle] = useState(initial.title);
  const [request, setRequest] = useState<TripRequest>(initial.request);
  const [days, setDays] = useState<DraftStop[][]>(
    initial.days.length > 0 ? initial.days.slice(0, ITINERARY_DAYS_MAX) : [[]],
  );
  const [active, setActive] = useState(
    Math.min(Math.max(initial.activeDay ?? 0, 0), Math.max(initial.days.length - 1, 0)),
  );
  const stops = days[active] ?? [];
  /** Sửa các điểm của ngày đang mở. */
  const setStops = (change: (list: DraftStop[]) => DraftStop[]) =>
    setDays((all) => all.map((d, i) => (i === active ? change(d) : d)));
  const multi = days.length > 1;
  const dates = days.map((_, i) => addDays(request.day, i));
  const activeDate = dates[active] ?? request.day;
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<Category | ''>('');
  const searchRef = useRef<HTMLInputElement>(null);
  const [shown, setShown] = useState(PAGE);
  const [checked, setChecked] = useState<ItineraryCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkFailed, setCheckFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  // Bấm Lưu lại với cùng lịch gửi cùng Idempotency-Key: api chỉ lưu một lần.
  const saveKeys = useRef(new SaveKeys());
  const [target, setTarget] = useState(tripId);
  const [failure, setFailure] = useState<Failure | null>(null);
  /** Phiên bản gửi kèm lần lưu tới; "Giữ bản của tôi" đổi nó thành bản người khác vừa lưu. */
  const [baseVersion, setBaseVersion] = useState(version);
  /** Bản người khác đã lưu sau khi mình đọc (`409 itinerary-conflict`). */
  const [conflict, setConflict] = useState<Itinerary | null>(null);
  const sessionRef = useRef(session);
  sessionRef.current = session;
  /** Tăng để kiểm tra lại dù bản nháp không đổi (sau một lần lưu bị từ chối). */
  const [recheck, setRecheck] = useState(0);
  // Báo bản nháp cho wizard sau mỗi lần sửa; ref để effect không chạy lại khi hàm đổi.
  const draftChanged = useRef(onDraftChange);
  draftChanged.current = onDraftChange;
  useEffect(() => {
    draftChanged.current?.({ title, origin: initial.origin, request, days, activeDay: active });
  }, [title, initial.origin, request, days, active]);
  // Một lần sửa của phiên là một lần đổi lịch (thêm, bớt, dời điểm, đổi giờ hay món:
  // docs/manual-vs-agent.md "Edits"), không phải mỗi phím gõ ở tên hay ô yêu cầu. So với bản trước
  // thay vì cờ "lần đầu": StrictMode chạy effect hai lần lúc mở, lần thứ hai không được tính.
  const lastDays = useRef(days);
  useEffect(() => {
    if (lastDays.current === days) return;
    lastDays.current = days;
    sessionRef.current?.edit();
  }, [days]);

  const byId = useMemo(() => new Map(places.map((p) => [p.id, p])), [places]);
  const group = groups.find((g) => g.id === target) ?? null;
  // Lập cho một nhóm: số người và tiền là của nhóm, như server sẽ dùng lúc lưu. Ô nhập vẫn giữ
  // giá trị tự nhập, để bỏ chọn nhóm thì quay lại đúng như cũ.
  // Mở cho một nhóm rồi chuyển sang tự nhập: tổng và cap trong request là của nhóm (bước trước ghép
  // vào), ô tự nhập chỉ có số người và trần mỗi người, nên bỏ chúng. Không thì lịch riêng bị lưu với
  // cap thấp nhất của nhóm làm trần.
  const effective = group
    ? groupRequest(request, group)
    : tripId
      ? withoutGroupFields(request)
      : request;
  const reqErrors = requestErrors(effective);
  const requestValid = Object.keys(reqErrors).length === 0;
  const inputs = useMemo(() => toDayInputs(days), [days]);
  /** Bản nháp gửi được, dạng chuỗi: effect chỉ chạy lại khi nội dung thật sự đổi. */
  const draftKey =
    requestValid && inputs ? JSON.stringify({ request: effective, days: inputs }) : null;

  useEffect(() => {
    if (draftKey === null) {
      setChecked(null);
      setChecking(false);
      return;
    }
    const controller = new AbortController();
    setChecking(true);
    const timer = setTimeout(() => {
      const draft: { request: TripRequest; days: NonNullable<typeof inputs> } =
        JSON.parse(draftKey);
      checkItinerary(draft.request, draft.days, controller.signal, sessionRef.current?.ref())
        .then((result) => {
          if (controller.signal.aborted) return;
          setChecked(result);
          setCheckFailed(false);
          setChecking(false);
        })
        .catch(() => {
          if (controller.signal.aborted) return;
          setChecked(null);
          setCheckFailed(true);
          setChecking(false);
        });
    }, CHECK_DELAY_MS);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [draftKey, recheck]);

  const patchRequest = (patch: Partial<TripRequest>) => setRequest((r) => ({ ...r, ...patch }));
  const patchStop = (key: string, change: (s: DraftStop) => DraftStop) =>
    setStops((list) => list.map((s) => (s.key === key ? change(s) : s)));

  function add(place: PlannerPlace) {
    // Khoá ngẫu nhiên: bản nháp khôi phục từ sessionStorage đã có các khoá cũ, bộ đếm sẽ trùng.
    const key = `new-${crypto.randomUUID()}`;
    setStops((list) => addStop(list, place, request.start, key, activeDate));
  }

  async function save(version = baseVersion) {
    if (!inputs || !requestValid || saving) return;
    setSaving(true);
    setFailure(null);
    setConflict(null);
    const input = {
      title: title.trim(),
      source,
      conversationId,
      tripId: target,
      origin: initial.origin,
      request: effective,
      days: inputs.map((dayStops) => ({ stops: dayStops })),
    };
    const sessionNow = sessionRef.current?.ref();
    try {
      const saved = itineraryId
        ? await replaceItinerary(itineraryId, input, version, sessionNow)
        : await createItinerary(input, saveKeys.current.for(input), sessionNow);
      onSaved(saved);
    } catch (e) {
      const current = conflictOf(e);
      if (current) {
        setConflict(current);
        setSaving(false);
        return;
      }
      if (e instanceof ApiProblem && e.slug === 'plan-rejected') setRecheck((n) => n + 1);
      setFailure(describeFailure(e));
      setSaving(false);
    }
  }

  const found = findPlaces(places, query, category);
  const categories = [...new Set(places.map((p) => p.category))].sort((a, b) =>
    (CATEGORY_LABEL[a] ?? a).localeCompare(CATEGORY_LABEL[b] ?? b, 'vi'),
  );
  const dayName = weekdayName(request.day);
  const titleOk = title.trim().length >= 1 && title.trim().length <= ITINERARY_TITLE_MAX;
  const violations = checked?.violations ?? [];
  /** Kết quả kiểm tra của ngày đang mở; chỉ dùng khi khớp đúng số ngày của bản nháp. */
  const dayCheck = checked?.days.length === days.length ? checked.days[active] : undefined;
  const dayViolations = dayCheck?.violations ?? [];
  /** Vi phạm không hiện được dưới một điểm của ngày đang mở: của ngày khác, hay của cả chuyến. */
  const general = violations.filter(
    (v) =>
      !v.placeId ||
      (multi && v.day !== undefined && v.day !== activeDate) ||
      !stops.some((s) => s.placeId === v.placeId),
  );
  const dayLabel = (day: string | undefined) => {
    const i = day === undefined ? -1 : dates.indexOf(day);
    return multi && i >= 0 ? `Ngày ${i + 1}: ` : '';
  };
  const emptyDay = days.findIndex((d) => d.length === 0);
  /** Điểm chưa chọn món: lúc lưu là vi phạm `no-item` (itineraries.md 3.2), `check` không báo. */
  const unfed = stopsWithoutItem(days);
  const canSave =
    titleOk &&
    requestValid &&
    inputs !== null &&
    emptyDay < 0 &&
    unfed === 0 &&
    !checking &&
    !!checked?.complete;

  /** Dòng của api cho một điểm dừng: cùng địa điểm, cùng giờ. */
  const viewOf = (s: DraftStop) =>
    dayCheck?.stops.find((v) => v.placeId === s.placeId && v.start === s.start && v.end === s.end);

  /** Từ ô "ngày trống": cuộn tới ô tìm địa điểm và đặt con trỏ vào đó. */
  function findPlace() {
    searchRef.current?.focus({ preventScroll: true });
    searchRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }

  function addDay() {
    if (days.length >= ITINERARY_DAYS_MAX) return;
    setDays((all) => [...all, []]);
    setActive(days.length);
  }

  function removeDay(index: number) {
    if (days.length <= 1) return;
    setDays((all) => all.filter((_, i) => i !== index));
    setActive((a) => Math.min(a > index ? a - 1 : a, days.length - 2));
  }

  const reqError = (field: string) =>
    reqErrors[field] ? (
      <span id={f(`${field}-error`)} className={styles.error}>
        {reqErrors[field]}
      </span>
    ) : null;
  const reqInvalid = (field: string) =>
    reqErrors[field] ? { 'aria-invalid': true, 'aria-describedby': f(`${field}-error`) } : {};

  let status: React.ReactNode;
  if (emptyDay >= 0) {
    status = (
      <div role="status" className={styles.asked}>
        <strong>{multi ? `Ngày ${emptyDay + 1} chưa có điểm nào` : 'Chưa có điểm nào'}</strong>
        <span>
          {multi
            ? 'Mỗi ngày cần ít nhất một điểm. Chọn ngày đó rồi thêm địa điểm, hoặc bỏ ngày đó đi.'
            : 'Thêm địa điểm ở danh sách bên dưới để bắt đầu.'}
        </span>
      </div>
    );
  } else if (!requestValid || inputs === null) {
    status = (
      <div role="status" className={styles.asked}>
        <strong>Chưa kiểm tra được</strong>
        <span>Sửa các ô đang báo lỗi rồi lịch sẽ được kiểm tra lại.</span>
      </div>
    );
  } else if (checkFailed && !checking) {
    status = (
      <div role="alert" className={styles.alert}>
        <strong>Không kiểm tra được lịch</strong>
        <button
          type="button"
          className={styles.textButton}
          onClick={() => setRecheck((n) => n + 1)}
        >
          Thử lại
        </button>
      </div>
    );
  } else if (!checked) {
    status = (
      <div role="status" className={styles.asked}>
        <strong>Đang kiểm tra lịch…</strong>
      </div>
    );
  } else if (violations.length > 0) {
    status = (
      <div role="alert" className={styles.alert}>
        <strong>
          Còn {violations.length} vi phạm{checking ? ' · đang kiểm tra lại…' : ''}
        </strong>
        {general.length > 0 ? (
          <ul>
            {general.map((v, i) => (
              <li key={`${v.rule}-${i}`}>
                {dayLabel(v.day)}
                {v.message}
              </li>
            ))}
          </ul>
        ) : (
          <span>Xem dòng đỏ dưới từng điểm{multi ? ' của từng ngày' : ''}.</span>
        )}
        {backHint && violations.some((v) => MONEY_RULES.has(v.rule)) && (
          <span className={styles.alertHint}>
            {group
              ? 'Muốn tăng ngân sách: đổi ở trang nhóm, rồi quay lại đây; lịch đang xếp vẫn còn.'
              : `Muốn tăng ngân sách hay đổi giờ: bấm "${backHint}", lịch đang xếp được giữ nguyên.`}
            {group && (
              <>
                {' '}
                <Link href={tripPath(group.id)}>Mở trang nhóm</Link>
              </>
            )}
          </span>
        )}
      </div>
    );
  } else {
    status = (
      <div role="status" className={styles.ok}>
        <strong>Lịch đạt mọi luật kiểm tra{checking ? ' · đang kiểm tra lại…' : ''}</strong>
        <span>{checkedRulesLine(checked.warnings)}</span>
      </div>
    );
  }

  return (
    <div className={styles.layout}>
      <div className={styles.column}>
        <section className={styles.card} aria-labelledby={f('trip')}>
          <h2 id={f('trip')} className={styles.sectionTitle}>
            Chuyến đi
          </h2>
          <div className={styles.field}>
            <label htmlFor={f('title')} className={styles.label}>
              Tên lịch
            </label>
            <input
              id={f('title')}
              type="text"
              className={styles.input}
              value={title}
              maxLength={ITINERARY_TITLE_MAX}
              aria-invalid={titleOk ? undefined : true}
              aria-describedby={titleOk ? undefined : f('title-error')}
              onChange={(e) => setTitle(e.target.value)}
            />
            {!titleOk && (
              <span id={f('title-error')} className={styles.error}>
                Đặt tên cho lịch.
              </span>
            )}
          </div>
          {!lockTarget && (
            <GroupChoice groups={groups} value={target} onChange={setTarget} name={f('for')} />
          )}
          <div className={styles.row3}>
            <div className={styles.field}>
              <label htmlFor={f('day')} className={styles.label}>
                {multi ? 'Ngày đầu' : 'Ngày đi'}
              </label>
              <input
                id={f('day')}
                type="date"
                className={styles.input}
                value={request.day}
                onChange={(e) => patchRequest({ day: e.target.value })}
                {...reqInvalid('day')}
              />
              {reqError('day') ??
                (dayName && (
                  <span className={styles.help}>
                    {dayName}
                    {multi
                      ? ` → ${weekdayName(dates[dates.length - 1] ?? '') ?? ''} ${shortDate(dates[dates.length - 1] ?? '')}`
                      : ''}
                  </span>
                ))}
            </div>
            <div className={styles.field}>
              <label htmlFor={f('start')} className={styles.label}>
                Bắt đầu
              </label>
              <input
                id={f('start')}
                type="time"
                className={styles.input}
                value={request.start}
                onChange={(e) => patchRequest({ start: e.target.value })}
                {...reqInvalid('start')}
              />
              {reqError('start')}
            </div>
            <div className={styles.field}>
              <label htmlFor={f('end')} className={styles.label}>
                Kết thúc
              </label>
              <input
                id={f('end')}
                type="time"
                className={styles.input}
                value={request.end}
                onChange={(e) => patchRequest({ end: e.target.value })}
                {...reqInvalid('end')}
              />
              {reqError('end')}
            </div>
          </div>
          {group ? (
            <div className={styles.field}>
              <GroupSummary group={group} multi={multi} />
              {reqError('budget') ?? reqError('people') ?? (
                <span className={styles.help}>
                  Lấy từ nhóm. Đổi tổng ngân sách hay mức chi ở trang nhóm.
                </span>
              )}
            </div>
          ) : (
            <div className={styles.row2}>
              <div className={styles.field}>
                <label htmlFor={f('people')} className={styles.label}>
                  Số người
                </label>
                <input
                  id={f('people')}
                  type="number"
                  inputMode="numeric"
                  className={styles.input}
                  min={1}
                  max={PEOPLE_MAX}
                  step={1}
                  value={Number.isFinite(request.people) ? request.people : ''}
                  onChange={(e) => patchRequest({ people: e.target.valueAsNumber })}
                  {...reqInvalid('people')}
                />
                {reqError('people')}
              </div>
              <div className={styles.field}>
                <label htmlFor={f('budget')} className={styles.label}>
                  Trần chi mỗi người{multi ? ' (cả chuyến)' : ''}
                </label>
                <div className={styles.inputSuffix}>
                  <input
                    id={f('budget')}
                    type="text"
                    inputMode="numeric"
                    className={styles.input}
                    placeholder="500.000"
                    value={
                      request.budgetPerPersonVnd > 0 ? money.format(request.budgetPerPersonVnd) : ''
                    }
                    onChange={(e) => patchRequest({ budgetPerPersonVnd: parseVnd(e.target.value) })}
                    {...reqInvalid('budget')}
                  />
                  <span aria-hidden="true">đ</span>
                </div>
                {reqError('budget')}
              </div>
            </div>
          )}
        </section>

        <section className={styles.card} aria-labelledby={f('stops')}>
          <h2 id={f('stops')} className={styles.sectionTitle}>
            {multi ? 'Lịch từng ngày' : 'Lịch trong ngày'}
          </h2>
          <div className={styles.dayStrip} role="group" aria-label="Các ngày của chuyến">
            {dates.map((day, i) => {
              const broken = checked?.days[i]?.violations.length ?? 0;
              const count = days[i]?.length ?? 0;
              return (
                <button
                  key={day}
                  type="button"
                  className={styles.dayCard}
                  aria-pressed={i === active}
                  onClick={() => setActive(i)}
                >
                  <span className={styles.dayNo}>Ngày {i + 1}</span>
                  <strong>{shortDate(day)}</strong>
                  <span>{weekdayName(day) ?? ''}</span>
                  <span className={`${styles.dayState} ${broken > 0 ? styles.dayStateBad : ''}`}>
                    {broken > 0 ? `${broken} lỗi` : count > 0 ? `${count} điểm` : 'Trống'}
                  </span>
                </button>
              );
            })}
            {days.length < ITINERARY_DAYS_MAX && (
              <button type="button" className={styles.dayAdd} onClick={addDay}>
                <PlusIcon size={18} />
                Thêm ngày
              </button>
            )}
          </div>

          <div className={styles.dayBar}>
            <div className={styles.dayBarText}>
              <h3>
                {weekdayName(activeDate)}, {shortDate(activeDate)}
              </h3>
              <p>
                {stops.length}/{ITINERARY_STOPS_MAX} điểm
                {stops[0] && stops[stops.length - 1]
                  ? ` · ${stops[0].start}–${stops[stops.length - 1]?.end ?? ''}`
                  : ''}
                {dayCheck ? ` · ${vnd(dayCheck.cost.perPersonVnd)} mỗi người` : ''}
              </p>
            </div>
            {multi && (
              <button type="button" className={styles.removeDay} onClick={() => removeDay(active)}>
                Bỏ ngày {active + 1}
              </button>
            )}
          </div>

          {stops.length === 0 ? (
            <div className={styles.emptyDay}>
              <span className={styles.emptyDayIcon}>
                <PinIcon size={22} />
              </span>
              <strong>Ngày này chưa có điểm nào</strong>
              <span>
                Tìm địa điểm ở phần bên dưới rồi bấm dấu cộng. Giờ đến được đặt sẵn vào lúc nơi đó
                mở cửa, bạn sửa lại cho vừa ý.
              </span>
              <button type="button" className={styles.secondary} onClick={findPlace}>
                Tìm địa điểm
              </button>
            </div>
          ) : (
            <ol className={styles.timeline}>
              {stops.map((s, i) => {
                const place = byId.get(s.placeId);
                const view = viewOf(s);
                const name = view?.name ?? place?.name ?? s.placeId;
                const error = stopError(s);
                const noItem = itemError(s);
                const own = dayViolations.filter((v) => v.placeId === s.placeId);
                const menu = place?.menu_items ?? [];
                const chosen = s.items.reduce((n, it) => n + it.quantity, 0);
                const bad = own.length > 0 || error !== null;
                return (
                  <li key={s.key} className={styles.tStop}>
                    {view && view.travelMinutesFromPrevious !== null && (
                      <>
                        <span className={styles.tRail} aria-hidden="true" />
                        <p className={styles.tLeg}>
                          <RouteIcon size={16} />
                          {view.travelMinutesFromPrevious} phút xe máy
                        </p>
                      </>
                    )}
                    <span className={styles.tTime} aria-hidden="true">
                      <strong>{s.start}</strong>
                      {s.end}
                    </span>
                    <span className={`${styles.tRail} ${styles.tDotRail}`} aria-hidden="true">
                      <span className={styles.tDot}>{i + 1}</span>
                    </span>
                    <div className={`${styles.tCard} ${bad ? styles.tCardBad : ''}`}>
                      <div className={styles.mHead}>
                        <div className={styles.stopMain}>
                          <Link
                            href={`/places/${s.placeId}`}
                            target="_blank"
                            className={styles.candName}
                          >
                            {name}
                          </Link>
                          {place && (
                            <span className={styles.candMeta}>
                              {CATEGORY_LABEL[place.category] ?? place.category} · {place.district}
                            </span>
                          )}
                        </div>
                        {view && (
                          <span className={styles.stopCost}>
                            <strong>{vnd(view.costPerPersonVnd)}</strong>
                            mỗi người
                          </span>
                        )}
                        <button
                          type="button"
                          className={styles.iconButton}
                          aria-label={`Bỏ ${name} khỏi lịch`}
                          onClick={() => setStops((list) => list.filter((x) => x.key !== s.key))}
                        >
                          <svg
                            aria-hidden="true"
                            width="18"
                            height="18"
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="2"
                            strokeLinecap="round"
                          >
                            <path d="M6 6l12 12M18 6L6 18" />
                          </svg>
                        </button>
                      </div>
                      <div className={styles.mTimes}>
                        <div className={styles.field}>
                          <label htmlFor={f(`${s.key}-start`)} className={styles.help}>
                            Đến lúc
                          </label>
                          <input
                            id={f(`${s.key}-start`)}
                            type="time"
                            className={styles.input}
                            value={s.start}
                            aria-invalid={error ? true : undefined}
                            aria-describedby={error ? f(`${s.key}-error`) : undefined}
                            onChange={(e) =>
                              patchStop(s.key, (x) => ({ ...x, start: e.target.value }))
                            }
                            // Xếp lại khi rời ô, không phải lúc đang gõ, để dòng không nhảy.
                            onBlur={() => setStops(sortStops)}
                          />
                        </div>
                        <div className={styles.field}>
                          <label htmlFor={f(`${s.key}-end`)} className={styles.help}>
                            Đi lúc
                          </label>
                          <input
                            id={f(`${s.key}-end`)}
                            type="time"
                            className={styles.input}
                            value={s.end}
                            aria-invalid={error ? true : undefined}
                            aria-describedby={error ? f(`${s.key}-error`) : undefined}
                            onChange={(e) =>
                              patchStop(s.key, (x) => ({ ...x, end: e.target.value }))
                            }
                            onBlur={() => setStops(sortStops)}
                          />
                        </div>
                        <div className={`${styles.field} ${styles.mNote}`}>
                          <label htmlFor={f(`${s.key}-note`)} className={styles.help}>
                            Ghi chú
                          </label>
                          <input
                            id={f(`${s.key}-note`)}
                            type="text"
                            className={styles.input}
                            placeholder="Không bắt buộc"
                            value={s.note}
                            maxLength={ITINERARY_NOTE_MAX}
                            onChange={(e) =>
                              patchStop(s.key, (x) => ({ ...x, note: e.target.value }))
                            }
                          />
                        </div>
                      </div>
                      {error && (
                        <span id={f(`${s.key}-error`)} className={styles.error}>
                          {error}
                        </span>
                      )}
                      {noItem && <span className={styles.error}>{noItem}</span>}
                      {own.length > 0 && (
                        <ul className={styles.mViolations}>
                          {own.map((v, j) => (
                            <li key={`${v.rule}-${j}`}>{v.message}</li>
                          ))}
                        </ul>
                      )}

                      {menu.length > 0 && (
                        <details className={styles.menu}>
                          <summary>
                            Vé và món{chosen > 0 ? ` · đã chọn ${chosen}` : ' · chưa chọn'}
                          </summary>
                          <ul>
                            {menu.map((m) => {
                              const q = quantityOf(s, m.item_id);
                              const change = (next: number) =>
                                patchStop(s.key, (x) => setQuantity(x, m.item_id, next));
                              return (
                                <li key={m.item_id}>
                                  <span>
                                    {m.name}
                                    <small>{vnd(m.price_vnd)}</small>
                                  </span>
                                  <span className={styles.qty}>
                                    <button
                                      type="button"
                                      aria-label={`Bớt một ${m.name}`}
                                      disabled={q === 0}
                                      onClick={() => change(q - 1)}
                                    >
                                      −
                                    </button>
                                    <output aria-label={`Số lượng ${m.name}`}>{q}</output>
                                    <button
                                      type="button"
                                      aria-label={`Thêm một ${m.name}`}
                                      disabled={q >= ITINERARY_QUANTITY_MAX}
                                      onClick={() => change(q + 1)}
                                    >
                                      +
                                    </button>
                                  </span>
                                </li>
                              );
                            })}
                          </ul>
                          <p className={styles.help}>Số lượng tính cho một người.</p>
                        </details>
                      )}
                    </div>
                  </li>
                );
              })}
            </ol>
          )}
        </section>

        <section className={styles.card} aria-labelledby={f('add')}>
          <div className={styles.pickHead}>
            <h2 id={f('add')} className={styles.sectionTitle}>
              Thêm địa điểm
            </h2>
            <span className={styles.help}>
              vào {multi ? `ngày ${active + 1}, ` : ''}
              {weekdayName(activeDate)} {shortDate(activeDate)}
            </span>
          </div>
          <label htmlFor={f('q')} className={styles.sr}>
            Tìm theo tên hoặc quận
          </label>
          <div className={styles.pickSearch}>
            <PinIcon size={18} />
            <input
              ref={searchRef}
              id={f('q')}
              type="search"
              className={styles.input}
              placeholder="Tìm theo tên hoặc quận, ví dụ: bến thành, quận 3"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setShown(PAGE);
              }}
            />
          </div>
          <div className={styles.catChips} role="group" aria-label="Lọc theo loại">
            {[null, ...categories].map((c) => (
              <button
                key={c ?? 'all'}
                type="button"
                className={styles.chip}
                aria-pressed={category === (c ?? '')}
                onClick={() => {
                  setCategory(c ?? '');
                  setShown(PAGE);
                }}
              >
                {c === null ? 'Tất cả' : (CATEGORY_LABEL[c] ?? c)}
              </button>
            ))}
          </div>
          {!canAddStop(stops) && (
            <p className={styles.help}>Ngày này đã đủ {ITINERARY_STOPS_MAX} điểm.</p>
          )}
          {found.length === 0 ? (
            <p className={styles.help}>Không có địa điểm nào khớp.</p>
          ) : (
            <ul className={styles.pickList}>
              {found.slice(0, shown).map((p) => {
                const here = stops.some((s) => s.placeId === p.id);
                const elsewhere = days.findIndex(
                  (d, i) => i !== active && d.some((s) => s.placeId === p.id),
                );
                const hours = openingLine(p.opening_hours, activeDate);
                return (
                  <li key={p.id} className={styles.pickRow}>
                    <div className={styles.stopMain}>
                      <Link href={`/places/${p.id}`} target="_blank" className={styles.candName}>
                        {p.name}
                      </Link>
                      <span className={styles.candMeta}>
                        {CATEGORY_LABEL[p.category] ?? p.category} · {p.district} · khoảng{' '}
                        {p.typical_duration_min} phút
                      </span>
                      <span className={styles.pickTags}>
                        {hours && (
                          <span className={hours.open ? styles.tagOpen : styles.tagClosed}>
                            <ClockIcon size={14} />
                            {hours.open ? hours.text : `Đóng cửa ${weekdayName(activeDate) ?? ''}`}
                          </span>
                        )}
                        {here ? (
                          <span className={styles.tagAdded}>Đã có trong ngày này</span>
                        ) : elsewhere >= 0 ? (
                          <span className={styles.tagAdded}>Đã có ở ngày {elsewhere + 1}</span>
                        ) : null}
                      </span>
                    </div>
                    <button
                      type="button"
                      className={styles.addButton}
                      disabled={!canAddStop(stops)}
                      aria-label={`Thêm ${p.name} vào lịch`}
                      title="Thêm vào lịch"
                      onClick={() => add(p)}
                    >
                      <PlusIcon size={20} />
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
          {found.length > shown && (
            <button
              type="button"
              className={styles.textButton}
              onClick={() => setShown((n) => n + PAGE)}
            >
              Hiện thêm ({found.length - shown} địa điểm nữa)
            </button>
          )}
        </section>
      </div>

      <aside className={styles.aside}>
        {status}
        {unfed > 0 && (
          <div role="status" className={styles.asked}>
            <strong>Còn {unfed} điểm chưa chọn món</strong>
            <span>
              Mỗi điểm cần ít nhất một món (vé vào cửa cũng là một món): mở &quot;Vé và món&quot;
              dưới điểm đó{multi ? ' ở từng ngày' : ''} để chọn.
            </span>
          </div>
        )}
        {checked && <RuleWarnings warnings={checked.warnings} label={(w) => dayLabel(w.day)} />}
        {checked && <CostPanel cost={checked.cost} dayCount={checked.days.length} />}
        {failure && (
          <div role="alert" className={styles.alert}>
            <strong>{failure.text}</strong>
            {failure.signIn && <Link href={SIGN_IN_PATH}>Đăng nhập lại</Link>}
          </div>
        )}
        {conflict && (
          <div role="alert" className={styles.alert}>
            <strong>{conflictMessage(conflict)}</strong>
            <div className={styles.actionRow}>
              <button
                type="button"
                className={styles.secondary}
                onClick={() => onConflictView?.(conflict)}
              >
                Xem bản mới
              </button>
              <button
                type="button"
                className={styles.secondary}
                disabled={saving}
                onClick={() => {
                  setBaseVersion(conflict.version);
                  void save(conflict.version);
                }}
              >
                Giữ bản của tôi
              </button>
            </div>
          </div>
        )}
        <div className={styles.actions}>
          <SaveTarget groups={groups} value={target} />
          <button
            type="button"
            className={styles.submit}
            disabled={!canSave || saving}
            onClick={() => void save()}
          >
            {saving ? 'Đang lưu…' : itineraryId ? 'Lưu thay đổi' : 'Lưu lịch'}
          </button>
          <button type="button" className={styles.secondary} onClick={onBack}>
            {backLabel}
          </button>
          <p className={styles.footNote}>
            Lịch chỉ được lưu khi đạt mọi luật: giờ mở cửa, không chồng giờ, đủ thời gian đi lại,
            trong trần chi, mỗi điểm có ít nhất một món.
          </p>
        </div>
      </aside>
    </div>
  );
}
