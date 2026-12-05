import { z } from 'zod';
import { MAX_SAFE, Vnd } from './plan';

/**
 * Shapes of `POST /agent/suggest`, `POST /agent/schedule` and the chat history of
 * `GET /agent/conversations` — docs/contract/agent.md.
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
 * Section 4.1 `context`: the largest context a model call of the request used, and the model's
 * window as the api is configured (`LLM_GATEWAY_CONTEXT_TOKENS`). `tokens` may exceed `limit`.
 */
export const AgentContext = z
  .object({
    tokens: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER),
    limit: z.number().int().min(1).max(Number.MAX_SAFE_INTEGER),
  })
  .passthrough();
export type AgentContext = z.infer<typeof AgentContext>;

/** `null` when no model call reported usage; `default`: an api deployed before the field parses. */
const SuggestContext = AgentContext.nullable().default(null);

/** Section 4.1, 4.7: a conversation id is a hyphenated uuid. */
export const ConversationId = z.string().uuid();

/**
 * Section 4.1 `conversationId`: `null` when the turn could not be saved; `default`: an api
 * deployed before the field parses.
 */
const SuggestConversationId = ConversationId.nullable().default(null);

export const SuggestQuestion = z
  .object({
    kind: z.literal('question'),
    text: z.string(),
    // `default`: an api deployed before this field still parses (Vercel and Render deploy apart).
    questions: z.array(AgentQuestion).max(AGENT_QUESTIONS_MAX).default([]),
    context: SuggestContext,
    conversationId: SuggestConversationId,
  })
  .passthrough();

export const SuggestCandidates = z
  .object({
    kind: z.literal('candidates'),
    text: z.string(),
    request: TripRequest,
    candidates: z.array(Candidate).min(1).max(12),
    warnings: z.array(z.string()),
    context: SuggestContext,
    conversationId: SuggestConversationId,
  })
  .passthrough();

/** Section 4.1: a question, or candidates to drop and pin. */
export const SuggestReply = z.discriminatedUnion('kind', [SuggestQuestion, SuggestCandidates]);
export type SuggestReply = z.infer<typeof SuggestReply>;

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
      })
      .passthrough(),
    violations: z.array(AgentViolation),
    complete: z.boolean(),
    warnings: z.array(z.string()),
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
      role: z.literal(role),
      kind: z.literal(kind),
      text: z.string().min(1),
      payload,
      createdAt: z.string().datetime({ offset: true }),
    })
    .passthrough();

/** The `kind` values of the section 4.7 table. */
export const STORED_MESSAGE_KINDS = [
  'text',
  'answers',
  'question',
  'candidates',
  'schedule',
] as const;

/** Section 4.7: one stored message, its `payload` read according to its `kind`. */
export const StoredMessage = z.discriminatedUnion('kind', [
  storedMessage('user', 'text', z.null()),
  storedMessage('user', 'answers', z.array(AgentAnswer).min(1).max(AGENT_ANSWERS_MAX)),
  storedMessage(
    'assistant',
    'question',
    z.object({ questions: z.array(AgentQuestion).max(AGENT_QUESTIONS_MAX) }).passthrough(),
  ),
  storedMessage(
    'assistant',
    'candidates',
    z
      .object({
        request: TripRequest,
        candidates: z.array(Candidate).min(1).max(12),
        warnings: z.array(z.string()),
      })
      .passthrough(),
  ),
  storedMessage('assistant', 'schedule', ScheduleReply),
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
} as const satisfies Record<string, { status: number; title: string; extra?: string }>;
export type AgentProblemSlug = keyof typeof AGENT_PROBLEMS;
