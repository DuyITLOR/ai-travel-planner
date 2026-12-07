import {
  ConversationId,
  type AgentQuestion,
  type Candidate,
  type ScheduleReply,
  type StoredMessage,
  type TripRequest,
} from '@atp/shared';
import type { AnswerPair } from './answers';

/** Trang chat; `?c=<id>` là cuộc đang mở. */
export const CHAT_PATH = '/trips/new';

/** `answers`: a user line that came from the question form, shown as `AnsweredMessage`. */
export type Line = { id: string; role: 'user' | 'assistant'; text: string; answers?: AnswerPair[] };
export type Offer = {
  id: string;
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
};
export type Asking = { id: string; questions: AgentQuestion[] };
/** An `error` message of section 4.1: the problem `type`/`status` the background turn met. */
export type TurnError = { type: string; status: number; text: string };

/** What the chat shows for a stored conversation (docs/contract/agent.md section 4.7). */
export type Restored = {
  lines: Line[];
  offer: Offer | null;
  plan: ScheduleReply | null;
  asking: Asking | null;
  /** The conversation ends on a turn that gave no answer: shown as a failure with a retry. */
  failure: TurnError | null;
};

/**
 * Stored messages back into the chat's state. Text messages become lines in order; a `schedule`
 * message is not a line (the live chat never sends it to the model either). The chat holds one
 * offer, one plan and one question form at a time, so only the latest of each comes back: the plan
 * only when it came after the latest offer, the form and an `error` only when the conversation
 * ends on them.
 */
export function restore(messages: StoredMessage[], newId: () => string): Restored {
  const lines: Line[] = [];
  let offer: Offer | null = null;
  let plan: ScheduleReply | null = null;
  let asking: Asking | null = null;
  let failure: TurnError | null = null;

  for (const m of messages) {
    asking = null;
    failure = null;
    switch (m.kind) {
      case 'text':
        lines.push({ id: newId(), role: 'user', text: m.text });
        break;
      case 'answers':
        lines.push({
          id: newId(),
          role: 'user',
          text: m.text,
          answers: m.payload.map(({ question, answer }) => ({ question, answer })),
        });
        break;
      case 'question':
        lines.push({ id: newId(), role: 'assistant', text: m.text });
        if (m.payload.questions.length > 0) {
          asking = { id: newId(), questions: m.payload.questions };
        }
        break;
      case 'candidates':
        lines.push({ id: newId(), role: 'assistant', text: m.text });
        offer = {
          id: newId(),
          request: m.payload.request,
          candidates: m.payload.candidates,
          warnings: m.payload.warnings,
        };
        plan = null;
        break;
      case 'schedule':
        plan = m.payload;
        break;
      case 'error':
        failure = { type: m.payload.type, status: m.payload.status, text: m.text };
        break;
    }
  }
  return { lines, offer, plan, asking, failure };
}

/** The address of a conversation, or of the empty chat for `null`. */
export function conversationHref(id: string | null): string {
  return id ? `${CHAT_PATH}?c=${encodeURIComponent(id)}` : CHAT_PATH;
}

/** `?c=` from the address, kept only when it has the shape of a conversation id (section 4.7). */
export function conversationParam(value: string | string[] | undefined): string | null {
  if (typeof value !== 'string') return null;
  const parsed = ConversationId.safeParse(value);
  return parsed.success ? parsed.data : null;
}

const dayTime = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});

/** `updatedAt` (UTC) as a short Ho Chi Minh City date and time, e.g. `09:14 05/12`. */
export function formatUpdatedAt(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  const parts = Object.fromEntries(dayTime.formatToParts(date).map((p) => [p.type, p.value]));
  return `${parts.hour}:${parts.minute} ${parts.day}/${parts.month}`;
}

const dayKey = new Intl.DateTimeFormat('en-CA', {
  timeZone: 'Asia/Ho_Chi_Minh',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
});

/** Days since 1970-01-01 of the Ho Chi Minh City calendar day `date` falls on. */
function vietnamDay(date: Date): number {
  const [y, m, d] = dayKey.format(date).split('-').map(Number);
  return Math.floor(Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1) / 86_400_000);
}

/** Groups of the history list, newest first, the way ChatGPT's sidebar reads. */
const GROUPS = [
  { label: 'Hôm nay', maxDays: 0 },
  { label: 'Hôm qua', maxDays: 1 },
  { label: '7 ngày trước', maxDays: 7 },
  { label: '30 ngày trước', maxDays: 30 },
  { label: 'Cũ hơn', maxDays: Infinity },
] as const;

/**
 * Conversations (already newest first, contract 4.6) split by how many Ho Chi Minh City calendar
 * days ago they were last updated. Empty groups are left out; an unreadable date counts as old.
 */
export function groupByDay<T extends { updatedAt: string }>(
  items: T[],
  now: Date = new Date(),
): { label: string; items: T[] }[] {
  const today = vietnamDay(now);
  const groups = GROUPS.map((g) => ({
    label: g.label as string,
    maxDays: g.maxDays,
    items: [] as T[],
  }));
  for (const item of items) {
    const date = new Date(item.updatedAt);
    const ago = Number.isNaN(date.getTime()) ? Infinity : Math.max(0, today - vietnamDay(date));
    groups.find((g) => ago <= g.maxDays)?.items.push(item);
  }
  return groups
    .filter((g) => g.items.length > 0)
    .map(({ label, items: list }) => ({ label, items: list }));
}
