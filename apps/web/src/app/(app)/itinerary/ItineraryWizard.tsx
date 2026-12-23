'use client';

import type {
  Candidate,
  ItineraryInput,
  ItinerarySource,
  ItinerarySummary,
  ScheduleReply,
  TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { schedule, suggest } from '@/lib/agent/api';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import { CHAT_PATH, type Choices, type Chosen, conversationHref } from '@/lib/agent/history';
import { awaitReply } from '@/lib/agent/reply';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { createItinerary, itineraryHref, openPlanSession } from '@/lib/itinerary/api';
import { PlanSessionTracker } from '@/lib/itinerary/editing';
import { SaveKeys } from '@/lib/itinerary/saveKey';
import { type Failure, describeFailure, describeTurnError } from '@/lib/itinerary/failure';
import { type PlannerPlace, defaultTitle, draftFrom } from '@/lib/itinerary/manual';
import {
  INTERESTS_MAX,
  addDays,
  evenShare,
  agentTripId,
  groupFields,
  perPersonVnd,
  requestMessage,
  weekdayName,
} from '@/lib/itinerary/request';
import {
  type ManualDraft,
  draftStopCount,
  loadManualDraft,
  saveManualDraft,
} from '@/lib/itinerary/manualDraft';
import { type Resume, loadResume, sameRequest, saveResume } from '@/lib/itinerary/resume';
import { routeDays } from '@/lib/itinerary/route';
import { interestLabel } from '@/lib/profile/labels';
import { type GroupOption, groupFormValues } from '@/lib/trips/groups';
import { AgentWorking } from './AgentWorking';
import { CandidatePicker } from './CandidatePicker';
import { DraftReview } from './DraftReview';
import { JourneyScene } from './JourneyScene';
import { type FormValues, type RainDay, ItineraryForm, peopleOf } from './ItineraryForm';
import styles from './itinerary.module.css';
import { type BuilderInitial, ManualBuilder } from './ManualBuilder';
import { RideScene } from './RideScene';
import { RouteMap } from './RouteMap';
import { SaveTarget } from './SaveTarget';
import { SavedList } from './SavedList';
import { StepBar } from './StepBar';

/** Một ngày đã chốt của chuyến nhiều ngày: lịch Agent dựng cho ngày đó. */
type DoneDay = NonNullable<Resume['done']>[number];

type Offer = {
  conversationId: string;
  text: string;
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
  /** Agent.md 4.1: lượt chấm điểm đã chạm giới hạn; màn chọn điểm hiện cảnh báo đỏ. Vắng ở bản giữ cũ. */
  limitReached?: boolean;
};

type Stage =
  | { name: 'form' }
  | { name: 'scoring' }
  | { name: 'picking'; offer: Offer; choices: Choices }
  | { name: 'building'; offer: Offer; choices: Choices }
  | { name: 'review'; offer: Offer; choices: Choices; chosen: Chosen; plan: ScheduleReply }
  | {
      name: 'manual';
      initial: BuilderInitial;
      source: ItinerarySource;
      conversationId: string | null;
      /** Bước quay về khi bấm nút lùi của màn xếp thủ công. */
      back: Stage;
    };

const STEP: Record<Stage['name'], number> = {
  form: 1,
  scoring: 2,
  picking: 3,
  building: 4,
  review: 6,
  manual: 5,
};

const TITLE: Record<Stage['name'], string> = {
  form: 'Tạo lịch trình',
  scoring: 'Agent đang chấm điểm',
  picking: 'Chọn điểm',
  building: 'Agent đang dựng lịch',
  review: 'Xem lại lịch',
  manual: 'Xếp lịch thủ công',
};

/**
 * Luồng lập lịch theo các artboard C (W07 → W08 → W09): form thay cho lời nhắn, Agent chấm điểm,
 * người dùng ghim/bỏ (xác nhận 1), Agent dựng lịch và server kiểm tra, người dùng xem lại (xác
 * nhận 2). Dùng đúng hai endpoint của trang chat (docs/contract/agent.md 4.1, 4.2). Chọn "Tự lập
 * thủ công" ở form thì đi thẳng tới màn xếp tay; lịch Agent dựng cũng mở được ở đó để sửa. Cả hai
 * đường đều lưu qua `/itineraries` (docs/contract/itineraries.md).
 */
export function ItineraryWizard({
  today,
  rainDays,
  profileInterests,
  places,
  saved,
  groups,
  initialTripId,
}: {
  today: string;
  rainDays: RainDay[];
  /** Mã sở thích trong hồ sơ du lịch: chọn sẵn trong form. */
  profileInterests: string[];
  /** Mọi địa điểm kèm thực đơn, cho màn xếp thủ công. */
  places: PlannerPlace[];
  /** Các lịch đã lưu của người dùng, hiện dưới form. */
  saved: ItinerarySummary[];
  /** Các nhóm của người dùng: chọn ở ô "Lập cho" đầu form, lịch lưu vào nhóm đó. */
  groups: GroupOption[];
  /** Nhóm chọn sẵn (mở từ trang nhóm). */
  initialTripId: string | null;
}) {
  const router = useRouter();
  const [tripId, setTripId] = useState(initialTripId);
  const initialGroup = groups.find((g) => g.id === initialTripId);
  const [values, setValues] = useState<FormValues>({
    day: today,
    days: 1,
    start: '08:00',
    end: '21:00',
    origin: '',
    who: 'solo',
    groupSize: 2,
    budgetTotalVnd: 0,
    lowestCapVnd: 0,
    interests: profileInterests.slice(0, INTERESTS_MAX),
    mode: 'agent',
    // Mở từ trang nhóm: số người và tiền là của nhóm, không hỏi lại.
    ...(initialGroup ? groupFormValues(initialGroup) : {}),
  });
  const [saving, setSaving] = useState(false);
  // Bấm Lưu lại với cùng lịch gửi cùng Idempotency-Key: api chỉ lưu một lần.
  const saveKeys = useRef(new SaveKeys());
  /** Phiên lập lịch (itineraries.md 4.8): từ lúc mở màn này tới lúc lưu, cho trang admin. */
  const session = useRef(new PlanSessionTracker());
  const draftKey = useRef(0);
  const newKey = () => `stop-${(draftKey.current += 1)}`;
  const [stage, setStage] = useState<Stage>({ name: 'form' });
  const [failure, setFailure] = useState<Failure | null>(null);
  /** Agent hỏi lại thay vì đề xuất điểm: câu của Agent và cuộc chat để trả lời tiếp. */
  const [asked, setAsked] = useState<{ text: string; conversationId: string } | null>(null);
  const controller = useRef<AbortController | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  /** Kết quả Agent gần nhất: "Sửa yêu cầu" hay tải lại trang vẫn quay lại được, khỏi chạy lại. */
  const [resume, setResume] = useState<Resume | null>(null);
  /** Đổi khi form cần mở lại với giá trị khác (ItineraryForm chỉ đọc `initial` lúc mount). */
  const [formKey, setFormKey] = useState(0);
  /**
   * Chuyến nhiều ngày: form của chuyến và các ngày đã chốt, theo thứ tự. Agent lập từng ngày một;
   * ngày đang lập là `done.length`. Gửi form khác đi thì bắt đầu lại từ ngày 1.
   */
  const [trip, setTrip] = useState<{ values: FormValues; done: DoneDay[] } | null>(null);

  /** Lịch đang xếp tay dở: quay lại form hay rời trang rồi về vẫn còn. */
  const [draft, setDraft] = useState<ManualDraft | null>(null);
  function keepDraft(next: ManualDraft | null) {
    setDraft(next);
    saveManualDraft(typeof window === 'undefined' ? undefined : window.sessionStorage, next);
  }

  /** Từ màn xếp tay về form: form mở lại với ngày, số ngày và giờ của lịch đang xếp. */
  function backFromManual(back: Stage) {
    if (draft) {
      setValues((v) => ({
        ...v,
        day: draft.request.day,
        days: draft.days.length,
        start: draft.request.start,
        end: draft.request.end,
        mode: 'manual',
      }));
      setFormKey((k) => k + 1);
    }
    setStage(back);
  }

  function remember(next: Resume | null) {
    setResume(next);
    saveResume(typeof window === 'undefined' ? undefined : window.sessionStorage, next);
  }

  useEffect(() => () => controller.current?.abort(), []);
  // Mở phiên khi mở màn tạo lịch mới. Mở hỏng thì lập lịch vẫn như thường, chỉ không đo.
  useEffect(() => {
    const opening = new AbortController();
    openPlanSession(null, opening.signal)
      .then((opened) => session.current.opened(opened.id))
      .catch(() => undefined);
    return () => opening.abort();
  }, []);
  // sessionStorage chỉ có ở trình duyệt: đọc sau khi mount để HTML của server và client khớp.
  useEffect(() => {
    setDraft(loadManualDraft(window.sessionStorage));
    const kept = loadResume(window.sessionStorage);
    if (!kept) return;
    setResume(kept);
    const keptValues = { ...kept.values, days: kept.values.days ?? 1 };
    setValues(keptValues);
    setTrip({ values: keptValues, done: kept.done ?? [] });
    setFormKey((k) => k + 1);
  }, []);
  // Đổi bước: đưa focus về tiêu đề để bàn phím và trình đọc màn hình theo kịp.
  const stageName = stage.name;
  const first = useRef(true);
  useEffect(() => {
    if (first.current) first.current = false;
    else headingRef.current?.focus();
  }, [stageName]);

  function begin(): AbortSignal {
    controller.current?.abort();
    controller.current = new AbortController();
    setFailure(null);
    setAsked(null);
    return controller.current.signal;
  }

  /** Mở lại kết quả đã giữ: bước xem lại nếu Agent đã dựng lịch, không thì bước chọn điểm. */
  function reopen(r: Resume, at: 'picking' | 'review') {
    setFailure(null);
    setAsked(null);
    const kept = { ...r.values, days: r.values.days ?? 1 };
    setValues(kept);
    setTrip({ values: kept, done: r.done ?? [] });
    if (at === 'review' && r.review) {
      setStage({
        name: 'review',
        offer: r.offer,
        choices: r.choices,
        chosen: r.review.chosen,
        plan: r.review.plan,
      });
    } else {
      setStage({ name: 'picking', offer: r.offer, choices: r.choices });
    }
  }

  /**
   * Agent chấm điểm cho ngày kế tiếp của chuyến. `fresh`: "Tạo lại" luôn gọi Agent; bấm gửi với
   * form y như cũ thì mở lại kết quả đã có. `prior`: các ngày đã chốt; thiếu thì lấy của chuyến
   * đang lập nếu form không đổi, không thì bắt đầu từ ngày 1.
   */
  async function score(v: FormValues, fresh = false, prior?: DoneDay[]) {
    const before = prior ?? (trip && sameRequest(trip.values, v) ? trip.done : []);
    if (
      !fresh &&
      resume &&
      sameRequest(resume.values, v) &&
      (resume.done ?? []).length === before.length
    ) {
      reopen(resume, 'picking');
      return;
    }
    setValues(v);
    setTrip({ values: v, done: before });
    setStage({ name: 'scoring' });
    const signal = begin();
    const people = peopleOf(v);
    // Ngày thứ k nhận phần chia đều của số tiền còn lại cho các ngày chưa lập.
    const index = before.length;
    const daysLeft = Math.max(v.days - index, 1);
    const spentTotal = before.reduce((n, d) => n + d.plan.cost.totalVnd, 0);
    const spentEach = before.reduce((n, d) => n + d.plan.cost.perPersonVnd, 0);
    const dayTotal =
      v.days > 1 ? evenShare(v.budgetTotalVnd - spentTotal, daysLeft) : v.budgetTotalVnd;
    const dayCap =
      v.days > 1 && v.lowestCapVnd > 0
        ? evenShare(v.lowestCapVnd - spentEach, daysLeft)
        : v.lowestCapVnd;
    const day = addDays(v.day, index);
    const text = requestMessage({
      day,
      start: v.start,
      end: v.end,
      origin: v.origin,
      people,
      budgetTotalVnd: dayTotal,
      interests: v.interests.map(interestLabel),
      trip: {
        dayIndex: index,
        dayCount: v.days,
        avoid: before.flatMap((d) => d.plan.stops.map((s) => s.name)),
      },
    });
    // "Cả nhóm" với một nhóm đã chọn: server lấy số người, tổng và các cap từ nhóm.
    const group = agentTripId(v.who, tripId);
    try {
      const accepted = await suggest([{ role: 'user', text }], signal, { tripId: group });
      const reply = await awaitReply(accepted.conversationId, accepted.messageId, signal);
      if (signal.aborted) return;
      if (reply.kind === 'candidates') {
        const offer: Offer = {
          conversationId: accepted.conversationId,
          text: reply.text,
          ...reply.payload,
          // Tổng của nhóm và mức trần là số người dùng nhập ở form (phần của ngày này khi chuyến
          // nhiều ngày): gắn vào yêu cầu để server kiểm tra ở bước xếp lịch và lúc lưu, không nhờ
          // model chép lại. Có nhóm thì server chỉ dùng chúng khi chúng thấp hơn mức của nhóm.
          // Ngày và mức chi của ngày này cũng lấy từ form: Agent lập từng ngày của chuyến.
          request: {
            ...reply.payload.request,
            ...(v.days > 1
              ? { day, budgetPerPersonVnd: perPersonVnd(dayTotal, reply.payload.request.people) }
              : {}),
            ...groupFields(reply.payload.request.people, dayTotal, dayCap),
          },
        };
        remember({ values: v, offer, choices: {}, done: before });
        setStage({ name: 'picking', offer, choices: {} });
        return;
      }
      if (reply.kind === 'error') {
        setFailure(describeTurnError(reply.payload.type, reply.payload.status, reply.text));
      } else {
        setAsked({ text: reply.text, conversationId: accepted.conversationId });
      }
      setStage({ name: 'form' });
    } catch (e) {
      if (signal.aborted) return;
      setFailure(describeFailure(e));
      setStage({ name: 'form' });
    }
  }

  async function build(offer: Offer, chosen: Chosen, choices: Choices) {
    const base = resume?.offer.conversationId === offer.conversationId ? resume : null;
    if (base) remember({ ...base, choices, review: undefined });
    setStage({ name: 'building', offer, choices });
    const signal = begin();
    try {
      const accepted = await schedule(offer.request, chosen, offer.conversationId, signal);
      const reply = await awaitReply(accepted.conversationId, accepted.messageId, signal);
      if (signal.aborted) return;
      if (reply.kind === 'schedule') {
        if (base) remember({ ...base, choices, review: { chosen, plan: reply.payload } });
        setStage({ name: 'review', offer, choices, chosen, plan: reply.payload });
        return;
      }
      setFailure(
        reply.kind === 'error'
          ? describeTurnError(reply.payload.type, reply.payload.status, reply.text)
          : { text: 'Agent chưa dựng được lịch. Thử lại nhé.', signIn: false },
      );
      setStage({ name: 'picking', offer, choices });
    } catch (e) {
      if (signal.aborted) return;
      setFailure(describeFailure(e));
      setStage({ name: 'picking', offer, choices });
    }
  }

  /** Bước 1 với "Tự lập thủ công": mở màn xếp tay với một lịch trống. */
  function startManual(v: FormValues) {
    setValues(v);
    setFailure(null);
    setAsked(null);
    setStage({
      name: 'manual',
      source: 'manual',
      conversationId: null,
      back: { name: 'form' },
      // Có lịch đang xếp dở thì giữ các điểm, chỉ thay yêu cầu (ngày, giờ, mức tiền) bằng form mới.
      initial: {
        title: draft?.title ?? defaultTitle(v.day, v.days),
        origin: v.origin.trim() || null,
        request: tripRequest(v, v.interests),
        days: Array.from({ length: v.days }, (_, i) => draft?.days[i] ?? []),
        activeDay: Math.min(draft?.activeDay ?? 0, v.days - 1),
      },
    });
  }

  /** TripRequest của cả chuyến: ngày đầu, khung giờ chung, mức tiền cho cả chuyến. */
  function tripRequest(v: FormValues, interests: string[]): TripRequest {
    const people = peopleOf(v);
    return {
      day: v.day,
      start: v.start,
      end: v.end,
      people,
      budgetPerPersonVnd: perPersonVnd(v.budgetTotalVnd, people),
      interests,
      ...groupFields(people, v.budgetTotalVnd, v.lowestCapVnd),
    };
  }

  /** Các ngày đã chốt cộng ngày đang xem lại. */
  const tripDays = (plan: ScheduleReply) => [...(trip?.done ?? []).map((d) => d.plan), plan];

  /** Chuyến nhiều ngày, chưa tới ngày cuối: chốt ngày này rồi để Agent lập ngày sau. */
  function nextDay(offer: Offer, plan: ScheduleReply) {
    const done = [
      ...(trip?.done ?? []),
      { conversationId: offer.conversationId, request: offer.request, plan },
    ];
    void score(values, true, done);
  }

  /** Bước 6: lưu nguyên lịch Agent vừa dựng rồi mở trang của lịch đó. */
  async function saveAgentPlan(offer: Offer, plan: ScheduleReply) {
    setSaving(true);
    setFailure(null);
    try {
      const plans = tripDays(plan);
      const multi = plans.length > 1;
      // Cuộc chat của từng ngày: Save kiểm tra điểm ghim của mọi ngày, không chỉ ngày đầu.
      const chats = [...(trip?.done ?? []).map((d) => d.conversationId), offer.conversationId];
      const input: ItineraryInput = {
        title: defaultTitle(multi ? values.day : offer.request.day, plans.length),
        source: 'agent',
        // Lịch nối với cuộc chat của ngày đầu; cuộc của mỗi ngày đi kèm ngày đó (`days[].conversationId`).
        conversationId: chats[0] ?? offer.conversationId,
        tripId,
        origin: values.origin.trim() || null,
        // Mức tiền khi lưu là của cả chuyến: server so tổng mọi ngày với nó.
        request: multi ? tripRequest(values, offer.request.interests) : offer.request,
        days: plans.map((p, d) => ({
          conversationId: chats[d] ?? null,
          stops: p.stops.map((s) => ({
            placeId: s.placeId,
            start: s.start,
            end: s.end,
            items: s.items.map((i) => ({ itemId: i.itemId, quantity: i.quantity })),
            note: null,
          })),
        })),
      };
      const itinerary = await createItinerary(
        input,
        saveKeys.current.for(input),
        session.current.ref(),
      );
      // Đã lưu: lần sau mở tab Lịch trình là một yêu cầu mới.
      remember(null);
      setTrip(null);
      router.push(itineraryHref(itinerary.id));
    } catch (e) {
      setFailure(describeFailure(e));
      setSaving(false);
    }
  }

  function cancel(back: Stage) {
    controller.current?.abort();
    setStage(back);
  }

  const request = 'offer' in stage ? stage.offer.request : null;
  const manual = stage.name === 'manual';
  const dayCount = trip?.values.days ?? values.days;
  const dayIndex = trip?.done.length ?? 0;
  const multi = dayCount > 1;
  /** Điểm đã có ở các ngày trước: không đề xuất lại ở bước chọn điểm. */
  const used = new Set((trip?.done ?? []).flatMap((d) => d.plan.stops.map((s) => s.placeId)));
  const subtitle = request
    ? [
        ...(multi ? [`Ngày ${dayIndex + 1}/${dayCount}`] : []),
        `${weekdayName(request.day) ?? ''} ${request.day}`.trim(),
        `${request.start}–${request.end}`,
        `${request.people} người`,
      ].join(' · ')
    : null;

  return (
    <main className={styles.page}>
      <div className={styles.head}>
        <h1 ref={headingRef} tabIndex={-1} className={styles.title}>
          {TITLE[stage.name]}
        </h1>
        {subtitle && <span className={styles.subtitle}>{subtitle}</span>}
        {/* Chat tự do với Agent là lối phụ của Lịch trình (không còn mục riêng trên thanh bên). */}
        {stage.name === 'form' && (
          <Link href={CHAT_PATH} className={styles.chatLink}>
            <SparkleIcon size={16} />
            Hỏi Agent bằng chat
          </Link>
        )}
      </div>
      {/* Màn xếp tay bỏ qua các bước của Agent nên không hiện thanh sáu bước. */}
      {!manual && <StepBar current={STEP[stage.name]} />}

      {failure && (
        <div role="alert" className={styles.alert}>
          <strong>{failure.text}</strong>
          {failure.signIn && <Link href={SIGN_IN_PATH}>Đăng nhập lại</Link>}
        </div>
      )}
      {asked && stage.name === 'form' && (
        <div role="status" className={styles.asked}>
          <strong>Agent cần hỏi thêm</strong>
          <span>{asked.text}</span>
          <Link href={conversationHref(asked.conversationId)}>Trả lời tiếp trong khung chat</Link>
        </div>
      )}

      {draft && draftStopCount(draft) > 0 && stage.name === 'form' && (
        <div role="status" className={`${styles.asked} ${styles.resume}`}>
          <strong>
            Bạn đang xếp dở một lịch: {draft.days.length > 1 ? `${draft.days.length} ngày, ` : ''}
            {draftStopCount(draft)} điểm
          </strong>
          <span>
            Sửa ngày, giờ hay ngân sách ở form rồi bấm &quot;Bắt đầu xếp lịch&quot;: các điểm đã xếp
            được giữ nguyên.
          </span>
          <div className={styles.resumeActions}>
            <button
              type="button"
              className={styles.secondary}
              onClick={() => startManual({ ...values, mode: 'manual' })}
            >
              Tiếp tục xếp
            </button>
            <button type="button" className={styles.linkButton} onClick={() => keepDraft(null)}>
              Bỏ lịch đang xếp
            </button>
          </div>
        </div>
      )}

      {trip && trip.done.length > 0 && stage.name === 'form' && (
        <div role="status" className={`${styles.asked} ${styles.resume}`}>
          <strong>
            Đã chốt {trip.done.length}/{trip.values.days} ngày của chuyến từ {trip.values.day}
          </strong>
          <span>
            Lập tiếp ngày {trip.done.length + 1} với yêu cầu cũ, hoặc gửi một yêu cầu khác để lập
            lại từ ngày 1.
          </span>
          <div className={styles.resumeActions}>
            <button
              type="button"
              className={styles.secondary}
              onClick={() => void score(trip.values, true, trip.done)}
            >
              Lập tiếp ngày {trip.done.length + 1}
            </button>
            <button
              type="button"
              className={styles.linkButton}
              onClick={() => {
                setTrip(null);
                remember(null);
              }}
            >
              Bỏ các ngày đã chốt
            </button>
          </div>
        </div>
      )}

      {resume && stage.name === 'form' && (
        <div role="status" className={`${styles.asked} ${styles.resume}`}>
          <strong>
            Agent đã chấm {resume.offer.candidates.length} điểm cho{' '}
            {(resume.values.days ?? 1) > 1
              ? `ngày ${(resume.done ?? []).length + 1}/${resume.values.days}, `
              : ''}
            {weekdayName(resume.offer.request.day) ?? ''} {resume.offer.request.day},{' '}
            {resume.offer.request.start}–{resume.offer.request.end}
          </strong>
          <span>
            Quay lại mà không phải chờ Agent chạy lại. Giữ nguyên yêu cầu rồi bấm gửi cũng mở lại
            kết quả này; đổi yêu cầu thì Agent chấm lại từ đầu.
          </span>
          <div className={styles.resumeActions}>
            <button
              type="button"
              className={styles.secondary}
              onClick={() => reopen(resume, 'picking')}
            >
              Quay lại chọn điểm
            </button>
            {resume.review && (
              <button
                type="button"
                className={styles.secondary}
                onClick={() => reopen(resume, 'review')}
              >
                Mở lịch Agent đã dựng
              </button>
            )}
            <button type="button" className={styles.linkButton} onClick={() => remember(null)}>
              Bỏ kết quả này
            </button>
          </div>
        </div>
      )}

      {stage.name === 'form' && (
        <ItineraryForm
          key={formKey}
          today={today}
          rainDays={rainDays}
          initial={values}
          groups={groups}
          tripId={tripId}
          onTripChange={setTripId}
          onSubmit={(v) => (v.mode === 'manual' ? startManual(v) : void score(v))}
        />
      )}
      {stage.name === 'form' && <SavedList itineraries={saved} />}
      {stage.name === 'manual' && (
        <ManualBuilder
          places={places}
          initial={stage.initial}
          source={stage.source}
          conversationId={stage.conversationId}
          groups={groups}
          tripId={tripId}
          backLabel={stage.back.name === 'review' ? 'Về lịch của Agent' : 'Sửa yêu cầu'}
          onBack={() =>
            stage.source === 'manual' ? backFromManual(stage.back) : setStage(stage.back)
          }
          onSaved={(itinerary) => {
            if (stage.source === 'manual') keepDraft(null);
            router.push(itineraryHref(itinerary.id));
          }}
          onDraftChange={stage.source === 'manual' ? keepDraft : undefined}
          session={session.current}
          backHint={stage.source === 'manual' ? 'Sửa yêu cầu' : undefined}
        />
      )}
      {stage.name === 'scoring' && (
        <AgentWorking
          scene={<JourneyScene />}
          title={
            multi
              ? `Agent đang chấm điểm cho ngày ${dayIndex + 1}/${dayCount}`
              : 'Agent đang lọc và chấm điểm các địa điểm'
          }
          lines={[
            ...(multi && dayIndex > 0
              ? [`Bỏ qua ${used.size} điểm đã có ở ${dayIndex} ngày trước`]
              : []),
            'Đọc yêu cầu: ngày, khung giờ, số người, trần chi',
            'Tìm trong các địa điểm của TP.HCM',
            'Chấm từng điểm theo sở thích của bạn',
          ]}
          onCancel={() => cancel({ name: 'form' })}
        />
      )}
      {stage.name === 'picking' && (
        <CandidatePicker
          agentText={stage.offer.text}
          request={stage.offer.request}
          candidates={stage.offer.candidates.filter((c) => !used.has(c.placeId))}
          warnings={stage.offer.warnings}
          limitReached={stage.offer.limitReached ?? false}
          initialChoices={stage.choices}
          onConfirm={(chosen, choices) => void build(stage.offer, chosen, choices)}
          onEdit={(choices) => {
            if (resume?.offer.conversationId === stage.offer.conversationId) {
              remember({ ...resume, choices });
            }
            setStage({ name: 'form' });
          }}
          onRegenerate={() => void score(values, true)}
        />
      )}
      {stage.name === 'building' && (
        <AgentWorking
          scene={<RideScene />}
          title="Agent đang dựng lịch trên các điểm bạn giữ"
          lines={[
            'Xếp thứ tự và giờ cho từng điểm',
            'Chọn món, tính tiền mỗi người',
            'Tự kiểm tra: giờ mở cửa, đường đi, ngân sách',
          ]}
          onCancel={() => cancel({ name: 'picking', offer: stage.offer, choices: stage.choices })}
        />
      )}
      {stage.name === 'review' && (
        <DraftReview
          plan={stage.plan}
          chatHref={conversationHref(stage.offer.conversationId)}
          saving={saving}
          saveLabel={
            dayIndex + 1 < dayCount
              ? `Chốt ngày ${dayIndex + 1}, sang ngày ${dayIndex + 2}`
              : multi
                ? `Lưu cả chuyến ${dayCount} ngày`
                : 'Lưu lịch'
          }
          route={
            <RouteMap
              // Các ngày đã chốt rồi ngày đang xem lại; mở sẵn ngày đang xem.
              days={routeDays(
                [
                  ...(trip?.done ?? []).map((d) => ({ day: d.request.day, stops: d.plan.stops })),
                  { day: stage.offer.request.day, stops: stage.plan.stops },
                ],
                places,
              )}
              initialDay={(trip?.done ?? []).length}
            />
          }
          progress={
            multi ? (
              <section className={styles.panel} aria-label="Các ngày của chuyến">
                <h2 className={styles.panelTitle}>
                  Ngày {dayIndex + 1}/{dayCount}
                </h2>
                <ul className={styles.dayDone}>
                  {(trip?.done ?? []).map((d, i) => (
                    <li key={d.request.day}>
                      Ngày {i + 1} · {d.request.day}: đã chốt {d.plan.stops.length} điểm,{' '}
                      {new Intl.NumberFormat('vi-VN').format(d.plan.cost.perPersonVnd)}đ mỗi người
                    </li>
                  ))}
                  <li>
                    Ngày {dayIndex + 1} · {stage.offer.request.day}: đang xem lại
                  </li>
                </ul>
                <p className={styles.help}>
                  Lúc lưu, server kiểm tra tổng tiền của cả {dayCount} ngày.
                </p>
              </section>
            ) : undefined
          }
          target={
            dayIndex + 1 < dayCount ? undefined : <SaveTarget groups={groups} value={tripId} />
          }
          onSave={() =>
            dayIndex + 1 < dayCount
              ? nextDay(stage.offer, stage.plan)
              : void saveAgentPlan(stage.offer, stage.plan)
          }
          onEditManually={() => {
            setFailure(null);
            setStage({
              name: 'manual',
              source: 'agent',
              conversationId: stage.offer.conversationId,
              back: stage,
              initial: multi
                ? {
                    title: defaultTitle(values.day, dayCount),
                    origin: values.origin.trim() || null,
                    request: tripRequest(values, stage.offer.request.interests),
                    // Các ngày đã chốt, ngày đang xem, rồi các ngày chưa lập để tự xếp.
                    days: Array.from({ length: dayCount }, (_, i) => {
                      const plan = tripDays(stage.plan)[i];
                      return plan ? draftFrom(plan.stops, newKey) : [];
                    }),
                    activeDay: dayIndex,
                  }
                : {
                    title: defaultTitle(stage.offer.request.day),
                    origin: values.origin.trim() || null,
                    request: stage.offer.request,
                    days: [draftFrom(stage.plan.stops, newKey)],
                  },
            });
          }}
          onPickAgain={() => {
            session.current.edit();
            setStage({ name: 'picking', offer: stage.offer, choices: stage.choices });
          }}
          onRebuild={() => {
            session.current.edit();
            void build(stage.offer, stage.chosen, stage.choices);
          }}
        />
      )}
    </main>
  );
}
