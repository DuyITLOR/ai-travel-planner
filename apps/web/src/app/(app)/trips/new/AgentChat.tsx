'use client';

import {
  AGENT_MESSAGE_MAX,
  AGENT_MESSAGES_MAX,
  type AgentContext,
  type ScheduleReply,
  type StoredMessage,
  type TripRequest,
} from '@atp/shared';
import Link from 'next/link';
import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ApiProblem } from '@/lib/api';
import type { AnswerPair } from '@/lib/agent/answers';
import { conversation, conversations, schedule, suggest } from '@/lib/agent/api';
import {
  CHAT_PATH,
  conversationHref,
  restore,
  selectionText,
  type Asking,
  type Chosen,
  type Line,
  type Offer,
  type ScheduleTurn,
  type TurnError,
} from '@/lib/agent/history';
import { REPLY_TIMEOUT_MS, pollReply, replyFor, watchConversation } from '@/lib/agent/realtime';
import { isNearBottom } from '@/lib/agent/scroll';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import appStyles from '../../app.module.css';
import { AgentAvatar } from './AgentAvatar';
import { CandidateList } from './CandidateList';
import styles from './chat.module.css';
import { ContextMeter } from './ContextMeter';
import { EmptyState } from './EmptyState';
import { AnsweredMessage } from './AnsweredMessage';
import { BackToForm } from './BackToForm';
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

/** 4.1: quá `REPLY_TIMEOUT_MS` mà chưa thấy tin Agent của lượt. */
class ReplyTimeout extends Error {}

/** Một lượt đang chờ tin Agent có `id > afterId` trong cuộc `conversationId` (mục 4.1, 4.8). */
type Pending = {
  conversationId: string;
  afterId: number;
  settle: (message: StoredMessage) => void;
};

/** Lỗi của api thành câu cho người dùng; rẽ nhánh theo slug (docs/contract/agent.md mục 4.3). */
function describe(e: unknown): Failure {
  if (e instanceof ReplyTimeout) {
    return { text: 'Agent chưa trả lời kịp, thử lại.', signIn: false, canRetry: true };
  }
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
  if (e.slug === 'turn-in-progress') {
    // Mục 2 bước 6a: lượt trước của cuộc (vd đã bấm Dừng) chưa xong; tin này chưa được lưu.
    return {
      text: 'Agent vẫn đang trả lời tin trước của cuộc này. Đợi tin đó tới rồi thử lại nhé.',
      signIn: false,
      canRetry: true,
    };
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

/** Tin `error` (mục 4.3): xử như problem cùng `type`/`status`; `text` thay cho `detail`. */
function describeTurnError(e: TurnError): Failure {
  return describe(new ApiProblem(e.status, e.type, [], e.text));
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
  // Mục 4.1: cửa sổ ngữ cảnh do `202` báo, để thanh ngữ cảnh vẫn hiện với tin Agent tới sau.
  const contextLimit = useRef<number | null>(null);
  // Lượt đang chờ tin Agent; `null` khi không chờ.
  const pending = useRef<Pending | null>(null);
  // `id` các tin đã hiện, để tin tới từ cả Realtime lẫn GET 4.7 chỉ hiện một lần.
  const seen = useRef(new Set<number>());
  // Đã Dừng lượt chờ tin sau `id` này: tin Agent đầu tiên tới sau đó không hiện (mục 4.3).
  const dropAfter = useRef<number | null>(null);
  // Lần Xếp lịch gần nhất, để Thử lại gửi lại đúng 4.2 khi cuộc kết thúc bằng tin lựa chọn (mục 4.3).
  const lastSelection = useRef<ScheduleTurn | null>(null);
  const linesRef = useRef<Line[]>([]);
  linesRef.current = lines;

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

  // Cuộc đang mở luôn được nghe (mục 4.8), để câu trả lời vẫn hiện khi tới sau khi tải lại trang.
  // Hàm xử lý đọc qua ref nên luôn thấy trạng thái mới nhất mà không phải subscribe lại.
  const onRealtime = useRef<(m: StoredMessage) => void>(() => {});
  const onSubscribed = useRef<() => void>(() => {});
  onRealtime.current = receive;
  onSubscribed.current = () => {
    const waiting = pending.current;
    if (waiting) void catchUp(waiting);
  };
  useEffect(() => {
    if (!conversationId) return;
    try {
      return watchConversation(
        conversationId,
        (m) => onRealtime.current(m),
        () => onSubscribed.current(),
      );
    } catch {
      // Supabase chưa cấu hình: không nghe được, hẹn giờ 130 s của lượt sẽ báo lỗi.
      return;
    }
  }, [conversationId]);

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
      seen.current = new Set(stored.messages.flatMap((m) => (m.id === undefined ? [] : [m.id])));
      dropAfter.current = null;
      lastSelection.current = restored.lastSelection;
      setLines(restored.lines);
      setOffer(restored.offer);
      setPlan(restored.plan);
      setAsking(restored.asking);
      setActiveConversation(stored.id);
      if (restored.failure) {
        setFailure(describeTurnError(restored.failure));
        retryLastTurn();
      }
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

  /**
   * Nút Thử lại gửi lại lượt cuối khi cuộc kết thúc bằng tin người dùng: tin lựa chọn thì gửi lại
   * 4.2 với đúng lựa chọn đó, tin khác thì gửi lại 4.1 (mục 4.3).
   */
  function retryLastTurn() {
    retry.current = () => {
      const history = linesRef.current;
      const last = history.at(-1);
      const selected = lastSelection.current;
      if (last?.selection) {
        if (selected) void arrange(selected.request, selected);
      } else if (last?.role === 'user') {
        void ask(history);
      }
    };
  }

  /**
   * Một tin Agent (mục 4.7) vào chat như câu trả lời của lượt: câu hỏi, điểm đề xuất, lịch hoặc lỗi.
   */
  function show(m: StoredMessage) {
    if (m.id !== undefined) seen.current.add(m.id);
    switch (m.kind) {
      case 'question':
      case 'candidates': {
        const line: Line = { id: newId(), role: 'assistant', text: m.text };
        setLines((prev) => [...prev, line]);
        const limit = contextLimit.current;
        if (m.contextTokens != null && limit !== null) {
          setContext({ tokens: m.contextTokens, limit });
        } else if (m.contextTokens === null) {
          setContext(null);
        }
        if (m.kind === 'question') {
          const { questions } = m.payload;
          setAsking(questions.length > 0 ? { id: newId(), questions } : null);
        } else {
          setOffer({
            id: newId(),
            lineId: line.id,
            request: m.payload.request,
            candidates: m.payload.candidates,
            warnings: m.payload.warnings,
            limitReached: m.payload.limitReached,
          });
          setPlan(null);
        }
        break;
      }
      case 'schedule':
        // The selection turn is finished: a later error must not make Thử lại send it again.
        lastSelection.current = null;
        setPlan(m.payload);
        break;
      case 'error':
        setFailure(describeTurnError({ ...m.payload, text: m.text }));
        break;
      default:
        break;
    }
  }

  /** Một tin từ Realtime: kết thúc lượt đang chờ, hoặc là câu trả lời của một lượt trước đó. */
  function receive(m: StoredMessage) {
    if (m.role !== 'assistant' || m.id === undefined || seen.current.has(m.id)) return;
    const waiting = pending.current;
    if (waiting) {
      if (replyFor([m], waiting.afterId)) waiting.settle(m);
      return;
    }
    seen.current.add(m.id);
    const dropped = dropAfter.current;
    if (dropped !== null && m.id > dropped) {
      dropAfter.current = null;
      return;
    }
    show(m);
    if (m.kind === 'error') retryLastTurn();
    void loadHistory();
  }

  /** GET 4.7 một lần, bắt tin đã tới trước khi kênh sẵn sàng; lỗi thì chờ Realtime hay hẹn giờ. */
  async function catchUp(waiting: Pending) {
    try {
      const stored = await conversation(waiting.conversationId);
      const reply = replyFor(stored.messages, waiting.afterId);
      if (reply && pending.current === waiting) waiting.settle(reply);
    } catch {
      // Không đọc được lần này: Realtime hoặc hẹn giờ 130 s kết thúc việc chờ.
    }
  }

  /** Chờ tin Agent của lượt (mục 4.1, 4.8): từ Realtime hoặc GET 4.7, tối đa `REPLY_TIMEOUT_MS`. */
  function waitForReply(
    conversationId: string,
    afterId: number,
    signal: AbortSignal,
  ): Promise<StoredMessage> {
    return new Promise((resolve, reject) => {
      const done = () => {
        clearTimeout(timer);
        stopPolling();
        signal.removeEventListener('abort', onAbort);
        if (pending.current === waiting) pending.current = null;
      };
      const waiting: Pending = {
        conversationId,
        afterId,
        settle: (m) => {
          done();
          if (m.id !== undefined) seen.current.add(m.id);
          resolve(m);
        },
      };
      const onAbort = () => {
        done();
        // Dừng không huỷ lượt ở server: câu trả lời tới sau không chen vào chat đang xem.
        dropAfter.current = afterId;
        reject(signal.reason);
      };
      const timer = setTimeout(() => {
        done();
        dropAfter.current = afterId;
        reject(new ReplyTimeout());
      }, REPLY_TIMEOUT_MS);
      // Mục 4.8: Realtime có thể lỡ tin ở lượt đầu của cuộc vừa tạo, nên đọc lại 4.7 định kỳ.
      const stopPolling = pollReply(
        async () => (await conversation(conversationId)).messages,
        afterId,
        (m) => {
          if (pending.current === waiting) waiting.settle(m);
        },
      );
      signal.addEventListener('abort', onAbort);
      pending.current = waiting;
      void catchUp(waiting);
    });
  }

  async function ask(history: Line[]) {
    const signal = begin('suggest', () => void ask(history));
    try {
      // Hợp đồng nhận tối đa 20 tin; tin cuối luôn là của người dùng. Tin lựa chọn là thao tác
      // trên thẻ, không phải lời nói với model (mục 4.3).
      const messages = history
        .filter((l) => !l.selection)
        .slice(-AGENT_MESSAGES_MAX)
        .map(({ role, text }) => ({ role, text }));
      const accepted = await suggest(messages, signal, {
        conversationId: conversationRef.current,
        answers: history.at(-1)?.answers,
      });
      if (signal.aborted) return;
      contextLimit.current = accepted.contextLimit;
      seen.current.add(accepted.messageId);
      dropAfter.current = null;
      lastSelection.current = null;
      if (accepted.conversationId !== conversationRef.current)
        setActiveConversation(accepted.conversationId);
      void loadHistory();
      const reply = await waitForReply(accepted.conversationId, accepted.messageId, signal);
      // Đã Dừng hoặc bấm Cuộc mới trong lúc chờ: không đưa vào cuộc trò chuyện.
      if (signal.aborted) return;
      show(reply);
      void loadHistory();
    } catch (e) {
      if (!signal.aborted) setFailure(describe(e));
    } finally {
      finish(signal);
    }
  }

  /**
   * Bấm Xếp lịch: bong bóng lựa chọn (cùng chữ server lưu, mục 4.7) rồi gửi 4.2. Thẻ chỉ có sau một
   * lượt 4.1 đã lưu, nên luôn có cuộc; không có thì không gửi.
   */
  function onSchedule(offered: Offer, chosen: Chosen) {
    if (busy) return;
    if (!conversationRef.current) {
      setFailure(describe(new ApiProblem(404, 'conversation-not-found')));
      return;
    }
    const names = chosen.placeIds.map(
      (id) => offered.candidates.find((c) => c.placeId === id)?.name ?? id,
    );
    const line: Line = {
      id: newId(),
      role: 'user',
      text: selectionText(names, chosen.pinnedIds.length, chosen.droppedIds.length),
      selection: true,
    };
    stick.current = true;
    setLines((prev) => [...prev, line]);
    void arrange(offered.request, chosen);
  }

  /** 4.2: lưu lựa chọn, `202`, rồi chờ tin `schedule` hoặc `error` như một lượt 4.1 (mục 4.8). */
  async function arrange(request: TripRequest, chosen: Chosen) {
    const signal = begin('schedule', () => void arrange(request, chosen));
    lastSelection.current = { request, ...chosen };
    try {
      const id = conversationRef.current;
      if (!id) throw new ApiProblem(404, 'conversation-not-found');
      const accepted = await schedule(request, chosen, id, signal);
      if (signal.aborted) return;
      contextLimit.current = accepted.contextLimit;
      seen.current.add(accepted.messageId);
      dropAfter.current = null;
      void loadHistory();
      const reply = await waitForReply(accepted.conversationId, accepted.messageId, signal);
      // Đã Dừng hoặc bấm Cuộc mới trong lúc chờ: không đưa vào cuộc trò chuyện.
      if (signal.aborted) return;
      show(reply);
      void loadHistory();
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
    seen.current = new Set();
    dropAfter.current = null;
    lastSelection.current = null;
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

  const offerCards = offer && (
    <div className={styles.attached}>
      <CandidateList
        key={offer.id}
        request={offer.request}
        candidates={offer.candidates}
        warnings={offer.warnings}
        limitReached={offer.limitReached}
        disabled={busy !== null}
        initialChoices={offer.choices}
        onSchedule={(chosen) => onSchedule(offer, chosen)}
      />
    </div>
  );
  // A line cut away (a new conversation) leaves the cards at the end, as before.
  const offerAnchored = offer !== null && lines.some((l) => l.id === offer.lineId);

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
          {/* Điện thoại: lối về form Lịch trình và nút cuộc mới; máy tính có cả hai ở cột lịch sử. */}
          <div className={styles.threadBar}>
            <BackToForm />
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
          </div>

          <div className={styles.log} role="log" aria-live="polite">
            {lines.map((l) => (
              <Fragment key={l.id}>
                {l.role === 'user' && l.answers ? (
                  <AnsweredMessage pairs={l.answers} />
                ) : l.role === 'user' ? (
                  <p className={styles.fromUser}>
                    <span className={appStyles.sr}>Bạn: </span>
                    {l.text}
                  </p>
                ) : (
                  <div className={styles.agentTurn}>
                    <AgentAvatar />
                    <p className={styles.agentText}>
                      <span className={appStyles.sr}>Agent: </span>
                      {l.text}
                    </p>
                  </div>
                )}
                {/* The cards sit under the Agent line that brought them, so a later selection
                    bubble comes after them, as in the conversation (section 4.7 order). */}
                {offer?.lineId === l.id && offerCards}
              </Fragment>
            ))}

            {offer && !offerAnchored && offerCards}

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
