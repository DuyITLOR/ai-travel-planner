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

/**
 * `answers`: a user line that came from the question form, shown as `AnsweredMessage`.
 * `selection`: the user pressed Xếp lịch (section 4.2); shown, never sent to the model (4.3).
 */
export type Line = {
  id: string;
  role: 'user' | 'assistant';
  text: string;
  answers?: AnswerPair[];
  selection?: true;
};

/** What the user did with one candidate card; a card without a choice is kept. */
export type Choice = 'pinned' | 'dropped';
export type Choices = Record<string, Choice>;

/** Section 4.2 `placeIds` (kept, in card order), `pinnedIds` and `droppedIds`. */
export type Chosen = { placeIds: string[]; pinnedIds: string[]; droppedIds: string[] };
/** A whole 4.2 request but `conversationId`: what Thử lại sends again after a failed schedule. */
export type ScheduleTurn = Chosen & { request: TripRequest };

export type Offer = {
  id: string;
  /** The `id` of the Agent line that brought these cards: they are drawn right under it. */
  lineId: string;
  request: TripRequest;
  candidates: Candidate[];
  warnings: string[];
  /** Section 4.1: the turn hit 12 tool calls or 90 s; the cards carry a red warning. */
  limitReached: boolean;
  /** The pins and drops of the latest selection made on these cards, to show them again. */
  choices?: Choices;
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
  /**
   * The conversation ends on a `selection`, or a `selection` then an `error`: the schedule turn to
   * send again (section 4.3), with the `request` of the offer before it.
   */
  lastSelection: ScheduleTurn | null;
};

/** Section 4.7: at most 5 names, each cut to 60 characters. Same as `SELECTION_*` in model.rs. */
const SELECTION_NAMES_MAX = 5;
const SELECTION_NAME_LEN_MAX = 60;

/**
 * The `text` the server writes for a `selection` message (section 4.7), so the live bubble reads
 * the same as the stored one. Names are cut by characters (code points), as the server does.
 */
export function selectionText(names: string[], pinned: number, dropped: number): string {
  const shown = names
    .slice(0, SELECTION_NAMES_MAX)
    .map((n) => Array.from(n).slice(0, SELECTION_NAME_LEN_MAX).join(''));
  const more = names.length - SELECTION_NAMES_MAX;
  let text = `Xếp lịch với ${names.length} điểm: ${shown.join(', ')}`;
  if (more > 0) text += ` và ${more} điểm khác`;
  text += '.';
  if (pinned > 0) text += ` Ghim ${pinned} điểm.`;
  if (dropped > 0) text += ` Bỏ ${dropped} điểm.`;
  return text;
}

function choicesOf({ pinnedIds, droppedIds }: Chosen): Choices {
  const choices: Choices = {};
  for (const id of pinnedIds) choices[id] = 'pinned';
  for (const id of droppedIds) choices[id] = 'dropped';
  return choices;
}

/**
 * Stored messages back into the chat's state. Text messages become lines in order; a `schedule`
 * message is not a line (the live chat never sends it to the model either), a `selection` is a
 * line marked as such and its pins and drops go back onto the offer's cards. The chat holds one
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
  let lastSelection: ScheduleTurn | null = null;
  // Ghim/bỏ của tin `selection` mới nhất sau `offer`.
  let choices: Choices | undefined;

  for (const m of messages) {
    asking = null;
    failure = null;
    if (m.kind !== 'error') lastSelection = null;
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
      case 'selection': {
        const chosen: Chosen = {
          placeIds: [...m.payload.placeIds],
          pinnedIds: [...m.payload.pinnedIds],
          droppedIds: [...m.payload.droppedIds],
        };
        lines.push({ id: newId(), role: 'user', text: m.text, selection: true });
        if (offer) {
          choices = choicesOf(chosen);
          lastSelection = { request: offer.request, ...chosen };
        }
        break;
      }
      case 'candidates': {
        const lineId = newId();
        lines.push({ id: lineId, role: 'assistant', text: m.text });
        offer = {
          id: newId(),
          lineId,
          request: m.payload.request,
          candidates: m.payload.candidates,
          warnings: m.payload.warnings,
          limitReached: m.payload.limitReached,
        };
        choices = undefined;
        plan = null;
        break;
      }
      case 'schedule':
        plan = m.payload;
        break;
      case 'error':
        failure = { type: m.payload.type, status: m.payload.status, text: m.text };
        break;
    }
  }
  return {
    lines,
    offer: offer && choices ? { ...offer, choices } : offer,
    plan,
    asking,
    failure,
    lastSelection,
  };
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

/** Opening of every message the Lịch trình form writes (`requestMessage` in lib/itinerary/request.ts). */
const FORM_PREFIX = 'Lập lịch đi chơi TP.HCM ';

/**
 * The text of one history row. Conversations started from the Lịch trình form all open with the
 * same words, so the cut-off rows looked identical: drop them and lead with the day instead.
 */
export function historyLabel(title: string): string {
  if (!title.startsWith(FORM_PREFIX)) return title;
  const rest = title.slice(FORM_PREFIX.length).trim();
  if (!rest) return title;
  return rest.charAt(0).toLocaleUpperCase('vi-VN') + rest.slice(1);
}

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
