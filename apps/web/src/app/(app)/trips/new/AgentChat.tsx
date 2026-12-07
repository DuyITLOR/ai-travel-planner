'use client';

import {
  AGENT_MESSAGE_MAX,
  AGENT_MESSAGES_MAX,
  type AgentContext,
  type ScheduleReply,
  type TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ApiProblem } from '@/lib/api';
import type { AnswerPair } from '@/lib/agent/answers';
import { conversation, conversations, schedule, suggest } from '@/lib/agent/api';
import {
  CHAT_PATH,
  conversationHref,
  restore,
  type Asking,
  type Line,
  type Offer,
} from '@/lib/agent/history';
import { isNearBottom } from '@/lib/agent/scroll';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import appStyles from '../../app.module.css';
import { AgentAvatar } from './AgentAvatar';
import { CandidateList } from './CandidateList';
import styles from './chat.module.css';
import { ContextMeter } from './ContextMeter';
import { EmptyState } from './EmptyState';
import { AnsweredMessage } from './AnsweredMessage';
import { HistoryList, type HistoryState } from './HistoryList';
import { QuestionForm } from './QuestionForm';
import { ScheduleView } from './ScheduleView';

type Failure = { text: string; signIn: boolean; canRetry: boolean };
/** `open`: đang tải một cuộc đã lưu (docs/contract/agent.md mục 4.7). */
type Busy = 'suggest' | 'schedule' | 'open' | null;

const BUSY_TEXT: Record<Exclude<Busy, null>, string> = {
  suggest: 'Đang suy nghĩ…',
  schedule: 'Đang lên lịch…',
  open: 'Đang mở cuộc trò chuyện…',
};
/** Cách đáy khung chat không quá chừng này (px) thì tin mới tự kéo khung xuống. */
const NEAR_BOTTOM_PX = 80;
/** Nút Gửi vừa thành Dừng: bấm trong khoảng này là cú bấm thứ hai của một double click, bỏ qua. */
const STOP_GUARD_MS = 300;

/** Lỗi 4xx đã biết: câu tiếng Việt thay cho `detail` tiếng Anh của api. */
const CLIENT_ERRORS = new Map<string, string>([
  ['validation', 'Yêu cầu chưa hợp lệ. Kiểm tra lại lời nhắn hoặc các điểm đã chọn rồi thử lại.'],
  ['invalid-json', 'Trang gửi yêu cầu bị hỏng. Tải lại trang rồi thử lại.'],
  ['body-too-large', 'Cuộc trò chuyện quá dài. Bấm “Cuộc mới” để bắt đầu lại.'],
  ['unsupported-media-type', 'Trang gửi yêu cầu sai định dạng. Tải lại trang rồi thử lại.'],
  [
    'conversation-not-found',
    'Không tìm thấy cuộc trò chuyện này. Bấm “Cuộc mới” hoặc chọn một cuộc khác.',
  ],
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

function grow(el: HTMLTextAreaElement) {
  el.style.height = 'auto';
  el.style.height = `${el.scrollHeight}px`;
}

/** Ghi `?c=` lên thanh địa chỉ mà không điều hướng: chat không bị dựng lại, cuộc đang xem giữ nguyên. */
function showInAddressBar(id: string | null) {
  window.history.replaceState(window.history.state, '', conversationHref(id));
}

/** `initialConversationId`: `?c=` lúc mở trang (page.tsx), cuộc được tải ngay. */
export function AgentChat({ initialConversationId }: { initialConversationId: string | null }) {
  const [lines, setLines] = useState<Line[]>([]);
  const [draft, setDraft] = useState('');
  // Có `?c=` thì đã đang mở cuộc từ lần vẽ đầu, không nháy màn hình trống.
  const [busy, setBusy] = useState<Busy>(initialConversationId ? 'open' : null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [plan, setPlan] = useState<ScheduleReply | null>(null);
  const [asking, setAsking] = useState<Asking | null>(null);
  // Ngữ cảnh của câu trả lời gần nhất; request lỗi giữ giá trị cũ.
  const [context, setContext] = useState<AgentContext | null>(null);
  // Nút Gửi thành Dừng ở frame sau khi bắt đầu chờ, không ngay trong cú bấm Gửi.
  const [stopShown, setStopShown] = useState(false);
  // Có nội dung mới bên dưới trong lúc người dùng đang đọc phía trên.
  const [behind, setBehind] = useState(false);
  // Cuộc đang mở; `null` khi chưa lưu lượt nào. Ref để lượt gửi và nút Thử lại đọc giá trị mới nhất.
  const [conversationId, setConversationId] = useState<string | null>(initialConversationId);
  const conversationRef = useRef<string | null>(initialConversationId);
  const [historyState, setHistoryState] = useState<HistoryState>({ status: 'loading' });
  const historyController = useRef<AbortController | null>(null);

  const controller = useRef<AbortController | null>(null);
  const retry = useRef<(() => void) | null>(null);
  const counter = useRef(0);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const stopAt = useRef(0);

  const newId = () => `m${++counter.current}`;
  // Đang mở một cuộc đã lưu: chưa hiện màn hình trống, tránh nháy lời chào.
  const empty = lines.length === 0 && busy !== 'open';
  const stopping = busy !== null && stopShown;

  // Rời trang thì huỷ request đang chạy.
  useEffect(
    () => () => {
      controller.current?.abort();
      historyController.current?.abort();
    },
    [],
  );

  // Danh sách cuộc và cuộc trong `?c=` được tải một lần khi mở trang.
  useEffect(() => {
    void loadHistory();
    if (initialConversationId) void open(initialConversationId);
  }, []);

  // Máy có chuột: con trỏ vào ô chat ngay; trên điện thoại bàn phím không tự bật lên.
  useEffect(() => {
    if (window.matchMedia('(pointer: fine)').matches) inputRef.current?.focus();
  }, []);

  useEffect(() => {
    if (busy === null) return;
    const frame = requestAnimationFrame(() => {
      stopAt.current = performance.now();
      setStopShown(true);
    });
    return () => cancelAnimationFrame(frame);
  }, [busy]);

  // Chỉ bám đáy khi người dùng đang ở đáy; đang đọc phía trên thì hiện nút xuống tin mới nhất.
  useLayoutEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    if (stick.current) el.scrollTop = el.scrollHeight;
    else setBehind(true);
  }, [lines, offer, plan, busy, asking, failure]);

  function onScroll() {
    const el = scrollerRef.current;
    if (!el) return;
    stick.current = isNearBottom(el, NEAR_BOTTOM_PX);
    if (stick.current) setBehind(false);
  }

  function jumpToLatest() {
    const el = scrollerRef.current;
    if (!el) return;
    stick.current = true;
    setBehind(false);
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollTo({ top: el.scrollHeight, behavior: reduce ? 'auto' : 'smooth' });
  }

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
    setStopShown(false);
  }

  function cancel() {
    controller.current?.abort();
    controller.current = null;
    setBusy(null);
    setStopShown(false);
  }

  function onStop() {
    if (performance.now() - stopAt.current < STOP_GUARD_MS) return;
    cancel();
  }

  /** Danh sách cuộc (mục 4.6); gọi lại sau mỗi lượt đã lưu để cuộc vừa nhắn lên đầu. */
  async function loadHistory() {
    historyController.current?.abort();
    const c = new AbortController();
    historyController.current = c;
    setHistoryState((s) => (s.status === 'ready' ? s : { status: 'loading' }));
    try {
      const list = await conversations(c.signal);
      if (!c.signal.aborted) setHistoryState({ status: 'ready', items: list.conversations });
    } catch {
      if (!c.signal.aborted) setHistoryState({ status: 'error' });
    }
  }

  function setActiveConversation(id: string | null) {
    conversationRef.current = id;
    setConversationId(id);
    showInAddressBar(id);
  }

  /** Mở một cuộc đã lưu (mục 4.7): thay toàn bộ chat bằng các tin của cuộc đó. */
  async function open(id: string) {
    const signal = begin('open', () => void open(id));
    setLines([]);
    setOffer(null);
    setPlan(null);
    setAsking(null);
    setContext(null);
    setBehind(false);
    stick.current = true;
    try {
      const stored = await conversation(id, signal);
      if (signal.aborted) return;
      const restored = restore(stored.messages, newId);
      setLines(restored.lines);
      setOffer(restored.offer);
      setPlan(restored.plan);
      setAsking(restored.asking);
      setActiveConversation(stored.id);
    } catch (e) {
      if (signal.aborted) return;
      const failed = describe(e);
      // Cuộc đã mất hoặc không phải của mình (mục 4.3): bỏ `?c=`, lượt sau tạo cuộc mới.
      if (e instanceof ApiProblem && e.slug === 'conversation-not-found')
        setActiveConversation(null);
      setFailure(failed);
    } finally {
      finish(signal);
    }
  }

  async function ask(history: Line[]) {
    const signal = begin('suggest', () => void ask(history));
    try {
      // Hợp đồng nhận tối đa 20 tin; tin cuối luôn là của người dùng.
      const messages = history.slice(-AGENT_MESSAGES_MAX).map(({ role, text }) => ({ role, text }));
      const reply = await suggest(messages, signal, {
        conversationId: conversationRef.current,
        answers: history.at(-1)?.answers,
      });
      // Đã Dừng hoặc bấm Cuộc mới trong lúc câu trả lời về: không đưa vào cuộc trò chuyện.
      if (signal.aborted) return;
      setLines([...history, { id: newId(), role: 'assistant', text: reply.text }]);
      setContext(reply.context);
      // `null`: lượt này không lưu được (mục 4.1); cuộc đang mở, nếu có, vẫn giữ.
      if (reply.conversationId) {
        if (reply.conversationId !== conversationRef.current)
          setActiveConversation(reply.conversationId);
        void loadHistory();
      }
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
      const id = conversationRef.current;
      const reply = await schedule(request, placeIds, signal, id);
      if (signal.aborted) return;
      setPlan(reply);
      if (id) void loadHistory();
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
  function send(text: string, answers?: AnswerPair[]) {
    const line: Line = { id: newId(), role: 'user', text };
    if (answers && answers.length > 0) line.answers = answers;
    const history: Line[] = [...lines, line];
    stick.current = true;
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

  function onAnswer(text: string, pairs: AnswerPair[]) {
    if (busy || text === '') return;
    send(text, pairs);
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    // Enter gửi, Shift+Enter xuống dòng; không gửi khi đang gõ dấu tiếng Việt (IME).
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      e.currentTarget.form?.requestSubmit();
    }
  }

  /** Gợi ý chỉ điền vào ô chat để người dùng sửa rồi tự gửi. */
  function pick(text: string) {
    setDraft(text);
    const el = inputRef.current;
    if (!el) return;
    el.focus();
    requestAnimationFrame(() => grow(el));
  }

  /** Bắt đầu lại từ đầu; request đang chạy bị huỷ để câu trả lời muộn không rơi vào cuộc mới. */
  function newChat() {
    setActiveConversation(null);
    controller.current?.abort();
    controller.current = null;
    retry.current = null;
    setBusy(null);
    setStopShown(false);
    setLines([]);
    setOffer(null);
    setPlan(null);
    setAsking(null);
    setContext(null);
    setFailure(null);
    setDraft('');
    stick.current = true;
    setBehind(false);
    if (inputRef.current) {
      inputRef.current.style.height = '';
      inputRef.current.focus();
    }
  }

  /** Chọn một cuộc trong danh sách; đang mở đúng cuộc đó thì không tải lại. */
  function onOpen(id: string) {
    if (id === conversationRef.current && busy === null && lines.length > 0) return;
    void open(id);
  }

  const historyProps = {
    state: historyState,
    activeId: conversationId,
    onOpen,
    onRetry: () => void loadHistory(),
  };

  return (
    <>
      <HistoryList variant="sidebar" onNewChat={newChat} {...historyProps} />
      <div
        ref={scrollerRef}
        className={styles.scroller}
        data-empty={empty ? '' : undefined}
        onScroll={onScroll}
      >
        <section
          className={styles.thread}
          aria-busy={busy !== null}
          aria-label="Trò chuyện với Agent"
        >
          {!empty && (
            <button type="button" className={styles.newChat} onClick={newChat}>
              <svg
                aria-hidden="true"
                width="18"
                height="18"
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
              Cuộc mới
            </button>
          )}

          <div className={styles.log} role="log" aria-live="polite">
            {lines.map((l) =>
              l.role === 'user' && l.answers ? (
                <AnsweredMessage key={l.id} pairs={l.answers} />
              ) : l.role === 'user' ? (
                <p key={l.id} className={styles.fromUser}>
                  <span className={appStyles.sr}>Bạn: </span>
                  {l.text}
                </p>
              ) : (
                <div key={l.id} className={styles.agentTurn}>
                  <AgentAvatar />
                  <p className={styles.agentText}>
                    <span className={appStyles.sr}>Agent: </span>
                    {l.text}
                  </p>
                </div>
              ),
            )}

            {offer && (
              <div className={styles.attached}>
                <CandidateList
                  key={offer.id}
                  request={offer.request}
                  candidates={offer.candidates}
                  warnings={offer.warnings}
                  disabled={busy !== null}
                  onSchedule={(ids) => void arrange(offer.request, ids)}
                />
              </div>
            )}

            {plan && (
              <div className={styles.attached}>
                <ScheduleView plan={plan} />
              </div>
            )}

            {busy && (
              <div className={styles.agentTurn}>
                <AgentAvatar />
                <p className={styles.thinking}>{BUSY_TEXT[busy]}</p>
              </div>
            )}
          </div>

          {asking && (
            <div className={styles.attached}>
              <QuestionForm
                key={asking.id}
                questions={asking.questions}
                disabled={busy !== null}
                onAnswer={onAnswer}
              />
            </div>
          )}

          {failure && (
            <div role="alert" className={styles.agentTurn}>
              <AgentAvatar />
              <div className={styles.failure}>
                <p className={styles.failureText}>{failure.text}</p>
                {failure.signIn && (
                  <Link href={`${SIGN_IN_PATH}?next=${encodeURIComponent(CHAT_PATH)}`}>
                    Đăng nhập lại
                  </Link>
                )}
                {failure.canRetry && (
                  <button type="button" className={styles.retry} onClick={() => retry.current?.()}>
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
                      <path d="M3 12a9 9 0 0 1 15-6.7L21 8" />
                      <path d="M21 3v5h-5" />
                      <path d="M21 12a9 9 0 0 1-15 6.7L3 16" />
                      <path d="M8 16H3v5" />
                    </svg>
                    Thử lại
                  </button>
                )}
              </div>
            </div>
          )}

          {empty && <HistoryList variant="inline" {...historyProps} />}
          {empty && <EmptyState onPick={pick} />}
        </section>
      </div>

      <div className={styles.footer}>
        {behind && (
          <button
            type="button"
            className={styles.jump}
            aria-label="Xuống tin mới nhất"
            onClick={jumpToLatest}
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
              strokeLinejoin="round"
            >
              <path d="M12 5v14" />
              <path d="m19 12-7 7-7-7" />
            </svg>
          </button>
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
              grow(e.target);
            }}
          />
          <div className={styles.toolbar}>
            {context && <ContextMeter context={context} />}
            <button
              type={stopping ? 'button' : 'submit'}
              className={styles.send}
              data-stop={stopping ? '' : undefined}
              aria-label={stopping ? 'Dừng' : 'Gửi'}
              disabled={!stopping && busy === null && draft.trim() === ''}
              onClick={stopping ? onStop : undefined}
            >
              <span className={styles.sendDot}>
                <svg
                  aria-hidden="true"
                  className={styles.iconSend}
                  width="18"
                  height="18"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M12 19V5" />
                  <path d="m5 12 7-7 7 7" />
                </svg>
                <svg
                  aria-hidden="true"
                  className={styles.iconStop}
                  width="12"
                  height="12"
                  viewBox="0 0 12 12"
                >
                  <rect width="12" height="12" rx="2" fill="currentColor" />
                </svg>
              </span>
            </button>
          </div>
        </form>
        <p className={styles.disclaimer}>
          Agent có thể nhầm giờ mở cửa hoặc giá, hãy kiểm tra trước khi đi.
        </p>
      </div>
    </>
  );
}
