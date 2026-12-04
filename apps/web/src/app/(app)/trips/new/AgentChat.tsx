'use client';

import {
  AGENT_MESSAGE_MAX,
  AGENT_MESSAGES_MAX,
  type AgentContext,
  type AgentQuestion,
  type Candidate,
  type ScheduleReply,
  type TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { useEffect, useRef, useState } from 'react';
import { ApiProblem } from '@/lib/api';
import { schedule, suggest } from '@/lib/agent/api';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import appStyles from '../../app.module.css';
import { CandidateList } from './CandidateList';
import styles from './chat.module.css';
import { ContextMeter } from './ContextMeter';
import { QuestionForm } from './QuestionForm';
import { ScheduleView } from './ScheduleView';

type Line = { id: string; role: 'user' | 'assistant'; text: string };
type Offer = { id: string; request: TripRequest; candidates: Candidate[]; warnings: string[] };
type Asking = { id: string; questions: AgentQuestion[] };
type Failure = { text: string; signIn: boolean; canRetry: boolean };
type Busy = 'suggest' | 'schedule' | null;

const THIS_PAGE = '/trips/new';

/** Lỗi 4xx đã biết: câu tiếng Việt thay cho `detail` tiếng Anh của api. */
const CLIENT_ERRORS = new Map<string, string>([
  ['validation', 'Yêu cầu chưa hợp lệ. Kiểm tra lại lời nhắn hoặc các điểm đã chọn rồi thử lại.'],
  ['invalid-json', 'Trang gửi yêu cầu bị hỏng. Tải lại trang rồi thử lại.'],
  ['body-too-large', 'Cuộc trò chuyện quá dài. Tải lại trang để bắt đầu cuộc mới.'],
  ['unsupported-media-type', 'Trang gửi yêu cầu sai định dạng. Tải lại trang rồi thử lại.'],
]);

/** Lỗi của api thành câu cho người dùng; rẽ nhánh theo slug (docs/contract/agent.md mục 4.3). */
function describe(e: unknown): Failure {
  if (!(e instanceof ApiProblem)) {
    return {
      text: 'Không kết nối được tới máy chủ hoặc câu trả lời bị hỏng. Thử lại sau.',
      signIn: false,
      canRetry: true,
    };
  }
  if (e.slug === 'unauthenticated' || e.status === 401) {
    return { text: 'Phiên đăng nhập đã hết hạn.', signIn: true, canRetry: false };
  }
  if (e.slug === 'agent-unavailable') {
    return { text: 'Agent đang tạm nghỉ. Thử lại sau ít phút.', signIn: false, canRetry: true };
  }
  if (e.slug === 'agent-failed') {
    return { text: 'Agent chưa trả lời được, thử lại.', signIn: false, canRetry: true };
  }
  const clientError = CLIENT_ERRORS.get(e.slug);
  if (clientError) {
    return { text: clientError, signIn: false, canRetry: false };
  }
  if (e.status >= 400 && e.status < 500) {
    // Slug lạ: hợp đồng cho hiện `detail` (mục 2).
    return { text: e.detail || 'Yêu cầu không hợp lệ.', signIn: false, canRetry: false };
  }
  return { text: 'Máy chủ đang bận. Thử lại sau giây lát.', signIn: false, canRetry: true };
}

export function AgentChat() {
  const [lines, setLines] = useState<Line[]>([]);
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState<Busy>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [plan, setPlan] = useState<ScheduleReply | null>(null);
  const [asking, setAsking] = useState<Asking | null>(null);
  // Ngữ cảnh của câu trả lời gần nhất; request lỗi giữ giá trị cũ.
  const [context, setContext] = useState<AgentContext | null>(null);

  const controller = useRef<AbortController | null>(null);
  const retry = useRef<(() => void) | null>(null);
  const counter = useRef(0);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const endRef = useRef<HTMLDivElement>(null);

  const newId = () => `m${++counter.current}`;

  // Rời trang thì huỷ request đang chạy.
  useEffect(() => () => controller.current?.abort(), []);

  useEffect(() => {
    endRef.current?.scrollIntoView?.({ block: 'nearest' });
  }, [lines, offer, plan, busy]);

  function begin(kind: Exclude<Busy, null>, again: () => void): AbortSignal {
    controller.current?.abort();
    const c = new AbortController();
    controller.current = c;
    retry.current = again;
    setBusy(kind);
    setFailure(null);
    return c.signal;
  }

  function finish(signal: AbortSignal) {
    if (controller.current?.signal !== signal) return;
    controller.current = null;
    setBusy(null);
  }

  function cancel() {
    controller.current?.abort();
    controller.current = null;
    setBusy(null);
  }

  async function ask(history: Line[]) {
    const signal = begin('suggest', () => void ask(history));
    try {
      // Hợp đồng nhận tối đa 20 tin; tin cuối luôn là của người dùng.
      const messages = history.slice(-AGENT_MESSAGES_MAX).map(({ role, text }) => ({ role, text }));
      const reply = await suggest(messages, signal);
      setLines([...history, { id: newId(), role: 'assistant', text: reply.text }]);
      setContext(reply.context);
      if (reply.kind === 'question') {
        setAsking(reply.questions.length > 0 ? { id: newId(), questions: reply.questions } : null);
      } else {
        setOffer({
          id: newId(),
          request: reply.request,
          candidates: reply.candidates,
          warnings: reply.warnings,
        });
        setPlan(null);
      }
    } catch (e) {
      if (!signal.aborted) setFailure(describe(e));
    } finally {
      finish(signal);
    }
  }

  async function arrange(request: TripRequest, placeIds: string[]) {
    const signal = begin('schedule', () => void arrange(request, placeIds));
    try {
      setPlan(await schedule(request, placeIds, signal));
    } catch (e) {
      if (!signal.aborted) setFailure(describe(e));
    } finally {
      finish(signal);
    }
  }

  /**
   * Gửi một tin của người dùng kèm cả hội thoại. Form câu hỏi đóng lại: lỗi thì nút Thử lại gửi lại
   * đúng lịch sử này, câu trả lời đã nằm trong đó.
   */
  function send(text: string) {
    const history: Line[] = [...lines, { id: newId(), role: 'user', text }];
    setLines(history);
    setAsking(null);
    void ask(history);
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const text = draft.trim();
    if (busy || text === '') return;
    setDraft('');
    if (inputRef.current) inputRef.current.style.height = '';
    send(text);
  }

  function onAnswer(text: string) {
    if (busy || text === '') return;
    send(text);
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    // Enter gửi, Shift+Enter xuống dòng; không gửi khi đang gõ dấu tiếng Việt (IME).
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      e.currentTarget.form?.requestSubmit();
    }
  }

  return (
    <section className={styles.chat} aria-busy={busy !== null} aria-label="Trò chuyện với Agent">
      {context && (
        <div className={styles.chatHead}>
          <ContextMeter context={context} />
        </div>
      )}
      <div className={styles.log} role="log" aria-live="polite">
        {lines.length === 0 && (
          <p className={styles.hint}>
            Ví dụ: “Mai đi 4 người, 9h–21h, mỗi người 500k, thích bảo tàng và cà phê.”
          </p>
        )}
        {lines.map((l) => (
          <p
            key={l.id}
            className={`${styles.bubble} ${l.role === 'user' ? styles.fromUser : styles.fromAgent}`}
          >
            <span className={appStyles.sr}>{l.role === 'user' ? 'Bạn: ' : 'Agent: '}</span>
            {l.text}
          </p>
        ))}

        {offer && (
          <CandidateList
            key={offer.id}
            request={offer.request}
            candidates={offer.candidates}
            warnings={offer.warnings}
            disabled={busy !== null}
            onSchedule={(ids) => void arrange(offer.request, ids)}
          />
        )}

        {plan && <ScheduleView plan={plan} />}

        {busy && (
          <div className={styles.waiting}>
            <span className={styles.spinner} aria-hidden="true" />
            <span>{busy === 'suggest' ? 'Agent đang suy nghĩ…' : 'Agent đang lên lịch…'}</span>
            <button type="button" className={appStyles.ghostButton} onClick={cancel}>
              Huỷ
            </button>
          </div>
        )}

        {failure && (
          <div role="alert" className={styles.failure}>
            <span>{failure.text}</span>
            {failure.signIn && (
              <Link href={`${SIGN_IN_PATH}?next=${encodeURIComponent(THIS_PAGE)}`}>
                Đăng nhập lại
              </Link>
            )}
            {failure.canRetry && (
              <button
                type="button"
                className={appStyles.ghostButton}
                onClick={() => retry.current?.()}
              >
                Thử lại
              </button>
            )}
          </div>
        )}
        <div ref={endRef} />
      </div>

      {asking && (
        <QuestionForm
          key={asking.id}
          questions={asking.questions}
          disabled={busy !== null}
          onAnswer={onAnswer}
        />
      )}

      <form onSubmit={onSubmit} className={styles.composer}>
        <label htmlFor="agent-message" className={appStyles.sr}>
          Lời nhắn cho Agent
        </label>
        <textarea
          ref={inputRef}
          id="agent-message"
          rows={1}
          maxLength={AGENT_MESSAGE_MAX}
          placeholder="Mô tả chuyến đi của bạn…"
          className={styles.input}
          value={draft}
          onKeyDown={onKeyDown}
          onChange={(e) => {
            setDraft(e.target.value);
            e.target.style.height = 'auto';
            e.target.style.height = `${e.target.scrollHeight}px`;
          }}
        />
        <button
          type="submit"
          className={appStyles.primaryButton}
          disabled={busy !== null || draft.trim() === ''}
        >
          Gửi
        </button>
      </form>
    </section>
  );
}
