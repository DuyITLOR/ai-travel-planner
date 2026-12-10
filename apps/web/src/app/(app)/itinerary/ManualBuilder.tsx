'use client';

import {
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
import { ApiProblem } from '@/lib/api';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { checkItinerary, createItinerary, replaceItinerary } from '@/lib/itinerary/api';
import { type Failure, describeFailure } from '@/lib/itinerary/failure';
import {
  type DraftStop,
  type PlannerPlace,
  addStop,
  canAddStop,
  findPlaces,
  quantityOf,
  requestErrors,
  setQuantity,
  sortStops,
  stopError,
  toStopInputs,
} from '@/lib/itinerary/manual';
import { PEOPLE_MAX, parseVnd, weekdayName } from '@/lib/itinerary/request';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import styles from './itinerary.module.css';
import { CostPanel, vnd } from './ScheduleTimeline';

const money = new Intl.NumberFormat('vi-VN');
/** Số địa điểm hiện mỗi lần trong danh sách thêm điểm. */
const PAGE = 8;
/** Chờ người dùng ngừng sửa chừng này rồi mới hỏi api kiểm tra. */
const CHECK_DELAY_MS = 400;

export type BuilderInitial = {
  title: string;
  origin: string | null;
  request: TripRequest;
  stops: DraftStop[];
};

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
  backLabel,
  onBack,
  onSaved,
}: {
  places: PlannerPlace[];
  initial: BuilderInitial;
  /** Có thì lưu đè lịch này (`PUT`), không thì tạo lịch mới (`POST`). */
  itineraryId?: string;
  source: ItinerarySource;
  conversationId: string | null;
  backLabel: string;
  onBack: () => void;
  onSaved: (itinerary: Itinerary) => void;
}) {
  const ids = useId();
  const f = (name: string) => `${ids}-${name}`;
  const [title, setTitle] = useState(initial.title);
  const [request, setRequest] = useState<TripRequest>(initial.request);
  const [stops, setStops] = useState<DraftStop[]>(initial.stops);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<Category | ''>('');
  const [shown, setShown] = useState(PAGE);
  const [checked, setChecked] = useState<ItineraryCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkFailed, setCheckFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  /** Tăng để kiểm tra lại dù bản nháp không đổi (sau một lần lưu bị từ chối). */
  const [recheck, setRecheck] = useState(0);
  const nextKey = useRef(0);

  const byId = useMemo(() => new Map(places.map((p) => [p.id, p])), [places]);
  const reqErrors = requestErrors(request);
  const requestValid = Object.keys(reqErrors).length === 0;
  const inputs = useMemo(() => toStopInputs(stops), [stops]);
  /** Bản nháp gửi được, dạng chuỗi: effect chỉ chạy lại khi nội dung thật sự đổi. */
  const draftKey = requestValid && inputs ? JSON.stringify({ request, stops: inputs }) : null;

  useEffect(() => {
    if (draftKey === null) {
      setChecked(null);
      setChecking(false);
      return;
    }
    const controller = new AbortController();
    setChecking(true);
    const timer = setTimeout(() => {
      const draft: { request: TripRequest; stops: NonNullable<typeof inputs> } =
        JSON.parse(draftKey);
      checkItinerary(draft.request, draft.stops, controller.signal)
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
    nextKey.current += 1;
    setStops((list) => addStop(list, place, request.start, `new-${nextKey.current}`));
  }

  async function save() {
    if (!inputs || !requestValid || saving) return;
    setSaving(true);
    setFailure(null);
    const input = {
      title: title.trim(),
      source,
      conversationId,
      origin: initial.origin,
      request,
      stops: inputs,
    };
    try {
      const saved = itineraryId
        ? await replaceItinerary(itineraryId, input)
        : await createItinerary(input);
      onSaved(saved);
    } catch (e) {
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
  const general = violations.filter(
    (v) => !v.placeId || !stops.some((s) => s.placeId === v.placeId),
  );
  const canSave =
    titleOk &&
    requestValid &&
    inputs !== null &&
    stops.length > 0 &&
    !checking &&
    !!checked?.complete;

  /** Dòng của api cho một điểm dừng: cùng địa điểm, cùng giờ. */
  const viewOf = (s: DraftStop) =>
    checked?.stops.find((v) => v.placeId === s.placeId && v.start === s.start && v.end === s.end);

  const reqError = (field: string) =>
    reqErrors[field] ? (
      <span id={f(`${field}-error`)} className={styles.error}>
        {reqErrors[field]}
      </span>
    ) : null;
  const reqInvalid = (field: string) =>
    reqErrors[field] ? { 'aria-invalid': true, 'aria-describedby': f(`${field}-error`) } : {};

  let status: React.ReactNode;
  if (stops.length === 0) {
    status = (
      <div role="status" className={styles.asked}>
        <strong>Chưa có điểm nào</strong>
        <span>Thêm địa điểm ở danh sách bên dưới để bắt đầu.</span>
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
              <li key={`${v.rule}-${i}`}>{v.message}</li>
            ))}
          </ul>
        ) : (
          <span>Xem dòng đỏ dưới từng điểm.</span>
        )}
      </div>
    );
  } else {
    status = (
      <div role="status" className={styles.ok}>
        <strong>Lịch đạt mọi luật kiểm tra{checking ? ' · đang kiểm tra lại…' : ''}</strong>
        <span>
          Giờ mở cửa · không chồng giờ · đường đi xe máy · mưa ở điểm ngoài trời · ngân sách
        </span>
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
          <div className={styles.row3}>
            <div className={styles.field}>
              <label htmlFor={f('day')} className={styles.label}>
                Ngày đi
              </label>
              <input
                id={f('day')}
                type="date"
                className={styles.input}
                value={request.day}
                onChange={(e) => patchRequest({ day: e.target.value })}
                {...reqInvalid('day')}
              />
              {reqError('day') ?? (dayName && <span className={styles.help}>{dayName}</span>)}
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
                Trần chi mỗi người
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
        </section>

        <section className={styles.card} aria-labelledby={f('stops')}>
          <h2 id={f('stops')} className={styles.sectionTitle}>
            Các điểm trong ngày{' '}
            <span className={styles.count}>
              {stops.length}/{ITINERARY_STOPS_MAX}
            </span>
          </h2>
          {stops.length === 0 ? (
            <p className={styles.help}>
              Lịch đang trống. Chọn địa điểm ở phần &quot;Thêm địa điểm&quot; bên dưới; giờ đến và
              giờ đi được điền sẵn, bạn sửa lại cho vừa ý.
            </p>
          ) : (
            <ol className={styles.mStops}>
              {stops.map((s, i) => {
                const place = byId.get(s.placeId);
                const view = viewOf(s);
                const name = view?.name ?? place?.name ?? s.placeId;
                const error = stopError(s);
                const own = violations.filter((v) => v.placeId === s.placeId);
                const menu = place?.menu_items ?? [];
                const chosen = s.items.reduce((n, it) => n + it.quantity, 0);
                return (
                  <li key={s.key} className={styles.mStop}>
                    {view && view.travelMinutesFromPrevious !== null && (
                      <p className={styles.travel}>{view.travelMinutesFromPrevious} phút xe máy</p>
                    )}
                    <div className={styles.mHead}>
                      <span className={styles.stopNum} aria-hidden="true">
                        {i + 1}
                      </span>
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
                          onChange={(e) => patchStop(s.key, (x) => ({ ...x, end: e.target.value }))}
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
                  </li>
                );
              })}
            </ol>
          )}
        </section>

        <section className={styles.card} aria-labelledby={f('add')}>
          <h2 id={f('add')} className={styles.sectionTitle}>
            Thêm địa điểm
          </h2>
          <div className={styles.mSearch}>
            <div className={styles.field}>
              <label htmlFor={f('q')} className={styles.label}>
                Tìm theo tên hoặc quận
              </label>
              <input
                id={f('q')}
                type="search"
                className={styles.input}
                placeholder="Ví dụ: bến thành, quận 3"
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setShown(PAGE);
                }}
              />
            </div>
            <div className={styles.field}>
              <label htmlFor={f('category')} className={styles.label}>
                Loại
              </label>
              <select
                id={f('category')}
                className={styles.input}
                value={category}
                onChange={(e) => {
                  setCategory(categories.find((c) => c === e.target.value) ?? '');
                  setShown(PAGE);
                }}
              >
                <option value="">Tất cả</option>
                {categories.map((c) => (
                  <option key={c} value={c}>
                    {CATEGORY_LABEL[c] ?? c}
                  </option>
                ))}
              </select>
            </div>
          </div>
          {!canAddStop(stops) && (
            <p className={styles.help}>Lịch đã đủ {ITINERARY_STOPS_MAX} điểm.</p>
          )}
          {found.length === 0 ? (
            <p className={styles.help}>Không có địa điểm nào khớp.</p>
          ) : (
            <ul className={styles.mResults}>
              {found.slice(0, shown).map((p) => {
                const times = stops.filter((s) => s.placeId === p.id).length;
                return (
                  <li key={p.id}>
                    <div className={styles.stopMain}>
                      <Link href={`/places/${p.id}`} target="_blank" className={styles.candName}>
                        {p.name}
                      </Link>
                      <span className={styles.candMeta}>
                        {CATEGORY_LABEL[p.category] ?? p.category} · {p.district} · khoảng{' '}
                        {p.typical_duration_min} phút
                        {times > 0 ? ' · đã có trong lịch' : ''}
                      </span>
                    </div>
                    <button
                      type="button"
                      className={styles.secondary}
                      disabled={!canAddStop(stops)}
                      aria-label={`Thêm ${p.name} vào lịch`}
                      onClick={() => add(p)}
                    >
                      Thêm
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
        {checked && <CostPanel cost={checked.cost} />}
        {failure && (
          <div role="alert" className={styles.alert}>
            <strong>{failure.text}</strong>
            {failure.signIn && <Link href={SIGN_IN_PATH}>Đăng nhập lại</Link>}
          </div>
        )}
        <div className={styles.actions}>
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
            trong trần chi.
          </p>
        </div>
      </aside>
    </div>
  );
}
