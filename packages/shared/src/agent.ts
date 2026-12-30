import { z } from 'zod';
import { MAX_SAFE, Vnd } from './plan';

/**
 * Shapes of `POST /agent/suggest` (its `202`), `POST /agent/schedule`, the chat history of
 * `GET /agent/conversations` and the Realtime rows of `agent_messages` — docs/contract/agent.md.
 * Matches the views in apps/api/src/agent/model.rs; `packages/shared/test/agent.test.ts`
 * checks this file against the contract.
 */

/** Section 4.1. Same limits as `MESSAGES_MAX` / `MESSAGE_LEN_MAX` in apps/api/src/agent/model.rs. */
export const AGENT_MESSAGES_MAX = 20;
export const AGENT_MESSAGE_MAX = 2000;
/** Section 4.2. Same as `PLACE_IDS_MAX` in apps/api/src/agent/model.rs. */
export const AGENT_PLACE_IDS_MAX = 12;

/** `HH:MM`, 00:00 to 23:59. */
const Time = z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/);
const Day = z.string().regex(/^\d{4}-\d{2}-\d{2}$/);
const PlaceId = z.string().regex(/^p\d{3}$/);

export const AgentMessage = z.object({
  role: z.enum(['user', 'assistant']),
  text: z.string().trim().min(1).max(AGENT_MESSAGE_MAX),
});
export type AgentMessage = z.infer<typeof AgentMessage>;

export const TripRequest = z
  .object({
    day: Day,
    start: Time,
    end: Time,
    people: z.number().int().min(1).max(20),
    budgetPerPersonVnd: Vnd,
    interests: z.array(z.string().min(1).max(40)).max(10),
    /** Tổng tiền cả nhóm; vắng khi đi một mình hoặc nhóm không đặt tổng (agent.md mục 3). */
    groupBudgetVnd: Vnd.optional(),
    /** Mức trần riêng của các thành viên có đặt; không dài hơn `people`. */
    memberCapsVnd: z.array(Vnd).max(20).optional(),
  })
  .passthrough()
  // `HH:MM` strings compare in time order.
  .refine((r) => r.end > r.start, { path: ['end'], message: 'end must be after start' });
export type TripRequest = z.infer<typeof TripRequest>;

export const Candidate = z
  .object({
    placeId: PlaceId,
    name: z.string(),
    category: z.string(),
    district: z.string(),
    indoorOutdoor: z.string(),
    ticketPriceVnd: Vnd.nullable(),
    score: z.number().int().min(0).max(10),
    reason: z.string().max(300),
    /** Server thêm điểm này cho đủ điểm (mục 4.1: 8 tới 12 theo độ dài khung giờ, đủ điểm ăn cho từng bữa); vắng khi Agent chọn. `score` của nó là 0. */
    addedByServer: z.literal(true).optional(),
  })
  .passthrough();
export type Candidate = z.infer<typeof Candidate>;

/**
 * Section 3 Question and 4.1 `questions`. Same limits as `QUESTIONS_MAX`, `OPTIONS_MAX`,
 * `QUESTION_LEN_MAX` and `OPTION_LEN_MAX` in apps/api/src/agent/model.rs.
 */
export const AGENT_QUESTIONS_MAX = 4;
export const AGENT_OPTIONS_MAX = 6;
export const AGENT_QUESTION_TEXT_MAX = 120;
export const AGENT_OPTION_MAX = 40;

export const AgentQuestion = z
  .object({
    /** Open set (`day`, `time`, `people`, `budget`, `q1`…): never branch on it. */
    id: z.string(),
    text: z.string().min(1).max(AGENT_QUESTION_TEXT_MAX),
    options: z.array(z.string().min(1).max(AGENT_OPTION_MAX)).max(AGENT_OPTIONS_MAX),
    multiple: z.boolean(),
  })
  .passthrough();
export type AgentQuestion = z.infer<typeof AgentQuestion>;

/**
 * What the web's context meter shows: `contextTokens` of the latest agent message (section 4.1,
 * 4.7) against the `contextLimit` of the `202`. `tokens` may exceed `limit`.
 */
export const AgentContext = z
  .object({
    tokens: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER),
    limit: z.number().int().min(1).max(Number.MAX_SAFE_INTEGER),
  })
  .passthrough();
export type AgentContext = z.infer<typeof AgentContext>;

/** Section 4.1, 4.7: a conversation id is a hyphenated uuid. */
export const ConversationId = z.string().uuid();

/** Section 4.1, 4.7: a message id, positive and larger for a later message. */
const MessageId = z.number().int().positive().max(Number.MAX_SAFE_INTEGER);
/** Section 4.1, 4.7 `contextTokens`: the largest context a model call of the turn used. */
const ContextTokens = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);

/**
 * Sections 4.1 and 4.2: the `202` of `POST /agent/suggest` and of `POST /agent/schedule`; the
 * reply arrives later (4.8).
 */
export const SuggestAccepted = z
  .object({
    conversationId: ConversationId,
    /**
     * The `id` of the user's message just saved (`text`, `answers` or `selection`): the reply is
     * the first agent message after it.
     */
    messageId: MessageId,
    contextLimit: z.number().int().min(1).max(Number.MAX_SAFE_INTEGER),
  })
  .passthrough();
export type SuggestAccepted = z.infer<typeof SuggestAccepted>;

export const AgentItem = z
  .object({
    itemId: z.string(),
    name: z.string(),
    unitPriceVnd: Vnd,
    quantity: z.number().int().min(1).max(20),
  })
  .passthrough();
export type AgentItem = z.infer<typeof AgentItem>;

export const AgentStop = z
  .object({
    placeId: PlaceId,
    name: z.string(),
    start: Time,
    end: Time,
    travelMinutesFromPrevious: z.number().int().min(0).max(MAX_SAFE).nullable(),
    items: z.array(AgentItem),
    costPerPersonVnd: Vnd,
  })
  .passthrough();
export type AgentStop = z.infer<typeof AgentStop>;

export const AgentViolation = z
  .object({
    /** Open set: clients must accept rule codes they do not know (section 5). */
    rule: z.string(),
    message: z.string(),
    /** Absent, never `null`, when the violation is not tied to a stop. */
    placeId: z.string().optional(),
    amountVnd: Vnd.optional(),
    limitVnd: Vnd.optional(),
  })
  .passthrough();
export type AgentViolation = z.infer<typeof AgentViolation>;

/**
 * Section 3 RuleWarning: something the rules could not check (`rain-unchecked`: no forecast for
 * the day, so an outdoor stop was not checked for rain). Never blocks and never counts towards
 * `complete`; the same shape as a violation.
 */
export const RuleWarning = z
  .object({
    /** Open set: clients must accept codes they do not know (section 5). */
    rule: z.string(),
    message: z.string(),
    /** Absent, never `null`, when the warning is not tied to a stop. */
    placeId: z.string().optional(),
  })
  .passthrough();
export type RuleWarning = z.infer<typeof RuleWarning>;

/** Section 4.4: tool calls of one plan. Same as `MAX_TOOL_CALLS` in apps/api/src/agent/run.rs. */
export const AGENT_TOOL_CALLS_MAX = 12;
/** Section 4.4: repair rounds of a schedule turn. Same as `REPAIR_ROUNDS` in apps/api/src/agent/run.rs. */
export const AGENT_REPAIR_ROUNDS_MAX = 2;
/** Section 3 `repairRounds`: messages stored before 22 Dec 2026 lack it. */
const RepairRounds = z.number().int().min(0).max(AGENT_REPAIR_ROUNDS_MAX).default(0);
/**
 * Section 3 `violationsBlocked`: the rule codes of the drafts sent back for repair, in order,
 * repeats kept. Open set, like `rule`. Messages stored before 22 Dec 2026 lack it.
 */
const ViolationsBlocked = z.array(z.string()).default([]);

export const ScheduleReply = z
  .object({
    text: z.string(),
    stops: z.array(AgentStop),
    cost: z
      .object({
        perPersonVnd: Vnd,
        people: z.number().int().min(1).max(20),
        totalVnd: Vnd,
        budgetPerPersonVnd: Vnd,
        groupBudgetVnd: Vnd.optional(),
      })
      .passthrough(),
    violations: z.array(AgentViolation),
    complete: z.boolean(),
    /** Section 3 ScheduleReply: a limit was hit (a refused call, the time, the repairs, or a server-built schedule), so a red warning shows even when complete. Messages stored before 13 Dec 2026 lack it. */
    limitReached: z.boolean().default(false),
    /** Section 3 ScheduleReply: tool calls of this schedule turn, the server's seeded ones included. Messages stored before 14 Dec 2026 lack it. */
    toolCalls: z.number().int().min(0).max(AGENT_TOOL_CALLS_MAX).default(0),
    /** Section 3 ScheduleReply: agent seconds of this schedule turn. Messages stored before 14 Dec 2026 lack it. */
    seconds: z.number().min(0).default(0),
    repairRounds: RepairRounds,
    violationsBlocked: ViolationsBlocked,
    warnings: z.array(z.string()),
    /** Section 3 ScheduleReply: the rules' warnings. Messages stored before 13 Dec 2026 lack it. */
    ruleWarnings: z.array(RuleWarning).default([]),
    /**
     * Section 3 ScheduleReply, section 4.5 "Ngày đi hợp lý": what the schedule still lacks to be
     * a good day (`meal-missing`, `eating-in-a-row`, `idle-gap`, `long-stay`, `route-detour`,
     * `budget-underused`; open set). Never blocks and never counts towards `complete`; the same shape as a
     * RuleWarning. Messages stored before 30 Dec 2026 lack it.
     */
    advice: z.array(RuleWarning).default([]),
  })
  .passthrough()
  .refine((r) => r.complete === (r.violations.length === 0), {
    path: ['complete'],
    message: 'complete is true exactly when there is no violation',
  });
export type ScheduleReply = z.infer<typeof ScheduleReply>;

/** Section 4.1 `answers`. Same limit as `ANSWERS_MAX` in apps/api/src/agent/model.rs. */
export const AGENT_ANSWERS_MAX = 4;

/** Section 4.1 `answers[]`: one question of the form and what the user answered. */
export const AgentAnswer = z
  .object({
    question: z.string().min(1).max(AGENT_MESSAGE_MAX),
    answer: z.string().min(1).max(AGENT_MESSAGE_MAX),
  })
  .passthrough();
export type AgentAnswer = z.infer<typeof AgentAnswer>;

/**
 * Section 4.2 `placeIds`, `pinnedIds`, `droppedIds`, and the 4.7 `payload` of a `selection`
 * message: what the user kept (in card order), pinned (among those kept) and dropped.
 */
export const AgentSelection = z
  .object({
    placeIds: z.array(PlaceId).min(1).max(AGENT_PLACE_IDS_MAX),
    pinnedIds: z.array(PlaceId).max(AGENT_PLACE_IDS_MAX),
    droppedIds: z.array(PlaceId).max(AGENT_PLACE_IDS_MAX),
  })
  .passthrough()
  .refine((s) => s.pinnedIds.every((id) => s.placeIds.includes(id)), {
    path: ['pinnedIds'],
    message: 'every pinned place is one of placeIds',
  })
  .refine((s) => !s.droppedIds.some((id) => s.placeIds.includes(id)), {
    path: ['droppedIds'],
    message: 'no dropped place is one of placeIds',
  });
export type AgentSelection = z.infer<typeof AgentSelection>;

/** Section 4.6: one conversation in the list. `updatedAt` is UTC (RFC 3339). */
export const ConversationSummary = z
  .object({
    id: ConversationId,
    title: z.string().min(1),
    updatedAt: z.string().datetime({ offset: true }),
  })
  .passthrough();
export type ConversationSummary = z.infer<typeof ConversationSummary>;

/** Section 4.6. Same limit as `LIST_MAX` in apps/api/src/agent/conversations.rs. */
export const AGENT_CONVERSATIONS_MAX = 50;

export const ConversationList = z
  .object({
    conversations: z.array(ConversationSummary).max(AGENT_CONVERSATIONS_MAX),
  })
  .passthrough();
export type ConversationList = z.infer<typeof ConversationList>;

const storedMessage = <R extends 'user' | 'assistant', K extends string, P extends z.ZodTypeAny>(
  role: R,
  kind: K,
  payload: P,
) =>
  z
    .object({
      /**
       * `optional`, unlike the contract: the 4.7 example leaves it out, and an api deployed before
       * the field still parses (Vercel and Render deploy apart). A message without it is never
       * taken as the reply of a 4.1 turn.
       */
      id: MessageId.optional(),
      role: z.literal(role),
      kind: z.literal(kind),
      text: z.string().min(1),
      payload,
      /** `null` for a user message, a schedule, an error, or without usage; absent on an older api. */
      contextTokens: ContextTokens.nullable().optional(),
      createdAt: z.string().datetime({ offset: true }),
    })
    .passthrough();

/** The `kind` values of the section 4.7 table. */
export const STORED_MESSAGE_KINDS = [
  'text',
  'answers',
  'selection',
  'question',
  'candidates',
  'schedule',
  'error',
] as const;

/** Section 4.7: one stored message, its `payload` read according to its `kind`. */
export const StoredMessage = z.discriminatedUnion('kind', [
  storedMessage('user', 'text', z.null()),
  storedMessage('user', 'answers', z.array(AgentAnswer).min(1).max(AGENT_ANSWERS_MAX)),
  /** Section 4.2: the user pressed Xếp lịch; never sent to the model. */
  storedMessage('user', 'selection', AgentSelection),
  storedMessage(
    'assistant',
    'question',
    z
      .object({
        questions: z.array(AgentQuestion).max(AGENT_QUESTIONS_MAX),
        /** Section 4.1: tool calls of the turn; they count toward the plan (4.4). Messages stored before 14 Dec 2026 lack it. */
        toolCalls: z.number().int().min(0).max(AGENT_TOOL_CALLS_MAX).default(0),
        /** Section 4.1: agent seconds of the turn; they count toward the plan (4.4). */
        seconds: z.number().min(0).default(0),
        /** Section 4.1, 4.4: true only on the question that ends a spent plan; absent is false. */
        limitReached: z.boolean().default(false),
      })
      .passthrough(),
  ),
  storedMessage(
    'assistant',
    'candidates',
    z
      .object({
        request: TripRequest,
        candidates: z.array(Candidate).min(1).max(12),
        warnings: z.array(z.string()),
        /** Section 4.1: a tool call was refused or the time ran out; the web shows a red warning. Messages stored before 14 Dec 2026 lack it. */
        limitReached: z.boolean().default(false),
        /** Section 4.1: tool calls of the turn, the server's own included; 4.2 has 12 minus this. */
        toolCalls: z.number().int().min(0).max(AGENT_TOOL_CALLS_MAX).default(0),
        /** Section 4.1: agent seconds of the turn, rounded up to the millisecond; 4.2 has 90 minus this. */
        seconds: z.number().min(0).default(0),
        /** Nhóm của lượt (mục 3 "Lượt có nhóm"); vắng khi lượt không có nhóm. */
        tripId: z.string().uuid().optional(),
      })
      .passthrough(),
  ),
  storedMessage('assistant', 'schedule', ScheduleReply),
  /** Sections 4.1, 4.2: the background turn gave no answer; handled like a problem of this type. */
  storedMessage(
    'assistant',
    'error',
    z
      .object({
        /** Open set, like problem types: a slug of section 2. */
        type: z.string().min(1),
        status: z.number().int().min(100).max(599),
        /** Section 4.1: tool calls of the failed turn; they count toward the plan (4.4). Messages stored before 14 Dec 2026 lack it. */
        toolCalls: z.number().int().min(0).max(AGENT_TOOL_CALLS_MAX).default(0),
        /** Section 4.1: agent seconds of the failed turn; they count toward the plan (4.4). */
        seconds: z.number().min(0).default(0),
        /** Section 4.7: the repairs before the failure; a 4.1 turn has `0` and `[]`. */
        repairRounds: RepairRounds,
        violationsBlocked: ViolationsBlocked,
      })
      .passthrough(),
  ),
]);
export type StoredMessage = z.infer<typeof StoredMessage>;

/**
 * Section 4.7: a message with a `kind` this client does not know is left out, rather than
 * failing the whole conversation. A known kind must still match its payload.
 */
const UnknownStoredMessage = z
  .object({
    kind: z.string().refine((k) => !(STORED_MESSAGE_KINDS as readonly string[]).includes(k), {
      message: 'a known kind must match its payload',
    }),
  })
  .passthrough()
  .transform(() => null);

/** Section 4.7: one conversation with its messages in the order they were sent. */
export const Conversation = z
  .object({
    id: ConversationId,
    title: z.string().min(1),
    messages: z
      .array(z.union([StoredMessage, UnknownStoredMessage]))
      .transform((list) => list.filter((m): m is StoredMessage => m !== null)),
  })
  .passthrough();
export type Conversation = z.infer<typeof Conversation>;

/**
 * Section 4.8: one `agent_messages` row as Supabase Realtime delivers it (`payload.new`), column
 * names in snake_case. `created_at` is Postgres's form: microseconds and `+00:00` are fine.
 */
export const AgentMessageRow = z
  .object({
    id: MessageId,
    conversation_id: ConversationId,
    role: z.enum(['user', 'assistant']),
    kind: z.string(),
    text: z.string(),
    payload: z.unknown(),
    context_tokens: ContextTokens.nullable(),
    created_at: z.string().datetime({ offset: true }),
  })
  .passthrough();
export type AgentMessageRow = z.infer<typeof AgentMessageRow>;

/**
 * A Realtime row as the section 4.7 message it is, or `null` when it does not have that shape
 * or its `kind` is one this client does not know: a bad row is left out, never thrown.
 */
export function rowToStoredMessage(value: unknown): StoredMessage | null {
  const row = AgentMessageRow.safeParse(value);
  if (!row.success) return null;
  const message = StoredMessage.safeParse({
    id: row.data.id,
    role: row.data.role,
    kind: row.data.kind,
    text: row.data.text,
    payload: row.data.payload,
    contextTokens: row.data.context_tokens,
    createdAt: row.data.created_at,
  });
  return message.success ? message.data : null;
}

/** Section 2 of the contract: every problem type, its status, title and extra member. */
export const AGENT_PROBLEMS = {
  'invalid-json': { status: 400, title: 'Malformed JSON' },
  validation: { status: 400, title: 'Invalid request', extra: 'errors' },
  unauthenticated: { status: 401, title: 'Authentication required' },
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  'body-too-large': { status: 413, title: 'Request body too large' },
  'unsupported-media-type': { status: 415, title: 'Unsupported media type' },
  internal: { status: 500, title: 'Internal error' },
  'agent-failed': { status: 502, title: 'The planning agent gave no usable answer' },
  'agent-unavailable': { status: 503, title: 'The planning agent is unavailable' },
  'database-unavailable': { status: 503, title: 'Database unavailable' },
  'conversation-not-found': { status: 404, title: 'Conversation not found' },
  'trip-not-found': { status: 404, title: 'Trip not found' },
  'turn-in-progress': { status: 409, title: 'A turn of this conversation is still running' },
} as const satisfies Record<string, { status: number; title: string; extra?: string }>;
export type AgentProblemSlug = keyof typeof AGENT_PROBLEMS;
