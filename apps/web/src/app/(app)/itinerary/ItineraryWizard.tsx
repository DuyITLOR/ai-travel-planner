'use client';

import type {
  Candidate,
  ItinerarySource,
  ItinerarySummary,
  ScheduleReply,
  TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { schedule, suggest } from '@/lib/agent/api';
import { type Choices, type Chosen, conversationHref } from '@/lib/agent/history';
import { awaitReply } from '@/lib/agent/reply';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { createItinerary, itineraryHref } from '@/lib/itinerary/api';
import { type Failure, describeFailure, describeTurnError } from '@/lib/itinerary/failure';
import { type PlannerPlace, defaultTitle, draftFrom } from '@/lib/itinerary/manual';
import {
  INTERESTS_MAX,
  groupFields,
  perPersonVnd,
  requestMessage,
  weekdayName,
} from '@/lib/itinerary/request';
import { type Resume, loadResume, sameRequest, saveResume } from '@/lib/itinerary/resume';
import { interestLabel } from '@/lib/profile/labels';
import { AgentWorking } from './AgentWorking';
import { CandidatePicker } from './CandidatePicker';
import { DraftReview } from './DraftReview';
import { JourneyScene } from './JourneyScene';
import { type FormValues, type RainDay, ItineraryForm, peopleOf } from './ItineraryForm';
import styles from './itinerary.module.css';
import { type BuilderInitial, ManualBuilder } from './ManualBuilder';
import { RideScene } from './RideScene';
import { SavedList } from './SavedList';
import { StepBar } from './StepBar';

type Offer = {
  conversationId: string;
  text: string;
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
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
}: {
  today: string;
  rainDays: RainDay[];
  /** Mã sở thích trong hồ sơ du lịch: chọn sẵn trong form. */
  profileInterests: string[];
  /** Mọi địa điểm kèm thực đơn, cho màn xếp thủ công. */
  places: PlannerPlace[];
  /** Các lịch đã lưu của người dùng, hiện dưới form. */
  saved: ItinerarySummary[];
}) {
  const router = useRouter();
  const [values, setValues] = useState<FormValues>({
    day: today,
    start: '08:00',
    end: '21:00',
    origin: '',
    who: 'solo',
    groupSize: 2,
    budgetTotalVnd: 0,
    lowestCapVnd: 0,
    interests: profileInterests.slice(0, INTERESTS_MAX),
    mode: 'agent',
  });
  const [saving, setSaving] = useState(false);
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

  function remember(next: Resume | null) {
    setResume(next);
    saveResume(typeof window === 'undefined' ? undefined : window.sessionStorage, next);
  }

  useEffect(() => () => controller.current?.abort(), []);
  // sessionStorage chỉ có ở trình duyệt: đọc sau khi mount để HTML của server và client khớp.
  useEffect(() => {
    const kept = loadResume(window.sessionStorage);
    if (!kept) return;
    setResume(kept);
    setValues(kept.values);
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
    setValues(r.values);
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

  /** `fresh`: "Tạo lại" luôn gọi Agent; bấm gửi với form y như cũ thì mở lại kết quả đã có. */
  async function score(v: FormValues, fresh = false) {
    if (!fresh && resume && sameRequest(resume.values, v)) {
      reopen(resume, 'picking');
      return;
    }
    setValues(v);
    setStage({ name: 'scoring' });
    const signal = begin();
    const text = requestMessage({
      day: v.day,
      start: v.start,
      end: v.end,
      origin: v.origin,
      people: peopleOf(v),
      budgetTotalVnd: v.budgetTotalVnd,
      interests: v.interests.map(interestLabel),
    });
    try {
      const accepted = await suggest([{ role: 'user', text }], signal);
      const reply = await awaitReply(accepted.conversationId, accepted.messageId, signal);
      if (signal.aborted) return;
      if (reply.kind === 'candidates') {
        const offer: Offer = {
          conversationId: accepted.conversationId,
          text: reply.text,
          ...reply.payload,
          // Tổng của nhóm và mức trần là số người dùng nhập ở form: gắn vào yêu cầu để server
          // kiểm tra ở bước xếp lịch và lúc lưu, không nhờ model chép lại.
          request: {
            ...reply.payload.request,
            ...groupFields(reply.payload.request.people, v.budgetTotalVnd, v.lowestCapVnd),
          },
        };
        remember({ values: v, offer, choices: {} });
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
    const people = peopleOf(v);
    setStage({
      name: 'manual',
      source: 'manual',
      conversationId: null,
      back: { name: 'form' },
      initial: {
        title: defaultTitle(v.day),
        origin: v.origin.trim() || null,
        request: {
          day: v.day,
          start: v.start,
          end: v.end,
          people,
          budgetPerPersonVnd: perPersonVnd(v.budgetTotalVnd, people),
          interests: v.interests,
          ...groupFields(people, v.budgetTotalVnd, v.lowestCapVnd),
        },
        stops: [],
      },
    });
  }

  /** Bước 6: lưu nguyên lịch Agent vừa dựng rồi mở trang của lịch đó. */
  async function saveAgentPlan(offer: Offer, plan: ScheduleReply) {
    setSaving(true);
    setFailure(null);
    try {
      const itinerary = await createItinerary({
        title: defaultTitle(offer.request.day),
        source: 'agent',
        conversationId: offer.conversationId,
        origin: values.origin.trim() || null,
        request: offer.request,
        stops: plan.stops.map((s) => ({
          placeId: s.placeId,
          start: s.start,
          end: s.end,
          items: s.items.map((i) => ({ itemId: i.itemId, quantity: i.quantity })),
          note: null,
        })),
      });
      // Đã lưu: lần sau mở tab Lịch trình là một yêu cầu mới.
      remember(null);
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
  const subtitle = request
    ? [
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
          <Link href={conversationHref(asked.conversationId)}>
            Trả lời tiếp trong trang Lập lịch
          </Link>
        </div>
      )}

      {resume && stage.name === 'form' && (
        <div role="status" className={`${styles.asked} ${styles.resume}`}>
          <strong>
            Agent đã chấm {resume.offer.candidates.length} điểm cho{' '}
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
          backLabel={stage.back.name === 'review' ? 'Về lịch của Agent' : 'Sửa yêu cầu'}
          onBack={() => setStage(stage.back)}
          onSaved={(itinerary) => router.push(itineraryHref(itinerary.id))}
        />
      )}
      {stage.name === 'scoring' && (
        <AgentWorking
          scene={<JourneyScene />}
          title="Agent đang lọc và chấm điểm các địa điểm"
          lines={[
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
          candidates={stage.offer.candidates}
          warnings={stage.offer.warnings}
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
          onSave={() => void saveAgentPlan(stage.offer, stage.plan)}
          onEditManually={() => {
            setFailure(null);
            setStage({
              name: 'manual',
              source: 'agent',
              conversationId: stage.offer.conversationId,
              back: stage,
              initial: {
                title: defaultTitle(stage.offer.request.day),
                origin: values.origin.trim() || null,
                request: stage.offer.request,
                stops: draftFrom(stage.plan.stops, newKey),
              },
            });
          }}
          onPickAgain={() =>
            setStage({ name: 'picking', offer: stage.offer, choices: stage.choices })
          }
          onRebuild={() => void build(stage.offer, stage.chosen, stage.choices)}
        />
      )}
    </main>
  );
}
