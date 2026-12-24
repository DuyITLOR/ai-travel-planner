import { z } from 'zod';
import {
  AgentStop,
  AgentViolation,
  Candidate,
  RuleWarning,
  ScheduleReply,
  TripRequest,
} from './agent';
import { Vnd } from './plan';

/**
 * Shapes of `/itineraries` (docs/contract/itineraries.md): a saved schedule of 1 to 7 days, built by
 * the agent or by hand. Matches the views in apps/api/src/itineraries/model.rs;
 * `itinerary.test.ts` checks this file against the contract.
 */

/** Section 3.2. Same limits as the constants in apps/api/src/itineraries/model.rs. */
export const ITINERARY_TITLE_MAX = 80;
export const ITINERARY_ORIGIN_MAX = 120;
export const ITINERARY_NOTE_MAX = 200;
export const ITINERARY_STOPS_MAX = 12;
/** Section 3.2 `days`. */
export const ITINERARY_DAYS_MAX = 7;
export const ITINERARY_ITEMS_MAX = 20;
export const ITINERARY_QUANTITY_MAX = 20;
/** Section 4.3. */
export const ITINERARY_LIST_MAX = 50;

const Time = z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/);
const Day = z.string().regex(/^\d{4}-\d{2}-\d{2}$/);
const Timestamp = z.string().datetime();

/** Section 3.1 `source`. An open set: a later version may add codes. */
export const ITINERARY_SOURCES = ['agent', 'manual'] as const;
export type ItinerarySource = (typeof ITINERARY_SOURCES)[number];

const Cost = z
  .object({
    perPersonVnd: Vnd,
    people: z.number().int().min(1).max(20),
    totalVnd: Vnd,
    budgetPerPersonVnd: Vnd,
    groupBudgetVnd: Vnd.optional(),
  })
  .passthrough();

/** A Stop of docs/contract/agent.md section 3 with the user's note. */
export const ItineraryStop = AgentStop.and(z.object({ note: z.string().nullable() }));
export type ItineraryStop = z.infer<typeof ItineraryStop>;

/** Section 3.1: a violation, with `day` on a trip of more than one day. */
export const ItineraryViolation = AgentViolation.and(z.object({ day: Day.optional() }));
export type ItineraryViolation = z.infer<typeof ItineraryViolation>;

/** Section 3.1 `warnings`: a RuleWarning, with `day` on a trip of more than one day. */
export const ItineraryWarning = RuleWarning.and(z.object({ day: Day.optional() }));
export type ItineraryWarning = z.infer<typeof ItineraryWarning>;

const DayCount = z.number().int().min(1).max(ITINERARY_DAYS_MAX);

/** Section 3.1 DayView, with the stops of an itinerary. */
export const ItineraryDay = z
  .object({
    day: Day,
    stops: z.array(ItineraryStop),
    cost: Cost,
    violations: z.array(AgentViolation),
    warnings: z.array(RuleWarning).default([]),
  })
  .passthrough();
export type ItineraryDay = z.infer<typeof ItineraryDay>;

/** Section 3.3: a DayView of a check, stops without notes. */
export const CheckDay = z
  .object({
    day: Day,
    stops: z.array(AgentStop),
    cost: Cost,
    violations: z.array(AgentViolation),
    warnings: z.array(RuleWarning).default([]),
  })
  .passthrough();
export type CheckDay = z.infer<typeof CheckDay>;

/** Section 3.1. */
export const Itinerary = z
  .object({
    id: z.string().uuid(),
    title: z.string(),
    source: z.string(),
    conversationId: z.string().uuid().nullable(),
    /** The group it is saved into (section 3.2 "Lưu vào nhóm"), or `null`. */
    tripId: z.string().uuid().nullable(),
    /** The caller saved it: only they delete it or move it out of its group. */
    mine: z.boolean(),
    /** Section 3.1: the caller may `PUT` it (its saver, or any member of its group). */
    canEdit: z.boolean().optional(),
    /** Section 3.1: 1 at creation, one more on each save; sent back as `version` on a `PUT`. */
    version: z.number().int().min(1).max(Number.MAX_SAFE_INTEGER).optional(),
    /** Section 3.1: who saved it last; `null` for one not saved since versions came. */
    updatedBy: z
      .object({ userId: z.string().uuid(), displayName: z.string().nullable() })
      .passthrough()
      .nullable()
      .optional(),
    origin: z.string().nullable(),
    request: TripRequest,
    dayCount: DayCount,
    days: z.array(ItineraryDay).min(1).max(ITINERARY_DAYS_MAX),
    stops: z.array(ItineraryStop),
    cost: Cost,
    violations: z.array(ItineraryViolation),
    /** Never blocks a save; data from before 13 Dec 2026 lacks it. */
    warnings: z.array(ItineraryWarning).default([]),
    complete: z.boolean(),
    createdAt: Timestamp,
    updatedAt: Timestamp,
  })
  .passthrough();
export type Itinerary = z.infer<typeof Itinerary>;

/** Section 3.3: the `200` of `POST /itineraries/check`. */
export const ItineraryCheck = z
  .object({
    dayCount: DayCount,
    days: z.array(CheckDay).min(1).max(ITINERARY_DAYS_MAX),
    stops: z.array(AgentStop),
    cost: Cost,
    violations: z.array(ItineraryViolation),
    warnings: z.array(ItineraryWarning).default([]),
    complete: z.boolean(),
  })
  .passthrough();
export type ItineraryCheck = z.infer<typeof ItineraryCheck>;

/** Section 3.4. */
export const ItinerarySummary = z
  .object({
    id: z.string().uuid(),
    title: z.string(),
    source: z.string(),
    day: Day,
    start: Time,
    end: Time,
    people: z.number().int().min(1).max(20),
    dayCount: DayCount,
    stopCount: z.number().int().min(0),
    tripId: z.string().uuid().nullable(),
    updatedAt: Timestamp,
  })
  .passthrough();
export type ItinerarySummary = z.infer<typeof ItinerarySummary>;

/** The `200` of section 4.3, and of 4.7 `GET /trips/{tripId}/itineraries`. */
export const ItineraryList = z
  .object({ itineraries: z.array(ItinerarySummary).max(ITINERARY_LIST_MAX) })
  .passthrough();
export type ItineraryList = z.infer<typeof ItineraryList>;

/** One stop of section 3.2: ids, times and quantities only; the server fills the rest. */
export type ItineraryStopInput = {
  placeId: string;
  start: string;
  end: string;
  items: { itemId: string; quantity: number }[];
  note: string | null;
};

/** Section 3.2: the body of `POST /itineraries` and `PUT /itineraries/{id}`. The web always
 * sends `days` (one entry for a one-day trip); day `d` is `request.day` plus `d` days. */
export type ItineraryInput = {
  title: string;
  source: ItinerarySource;
  conversationId: string | null;
  /** Save into this group; `null` keeps it private, and on a `PUT` takes it out of its group. */
  tripId: string | null;
  origin: string | null;
  request: TripRequest;
  /** `conversationId` of a day: the agent chat that built it, read on Save for its pins only
   * (section 3.2 "Điểm đã ghim"); not stored. */
  days: { conversationId?: string | null; stops: ItineraryStopInput[] }[];
  /** `PUT` only: the version the caller read (section 4.5); a newer one is `409`. */
  version?: number;
  /** Section 3.2 "Phiên lập lịch": the planning session this save closes. */
  session?: PlanSessionRef;
};

/** Section 3.2 `session`: `edits` 0 to `PLAN_SESSION_EDITS_MAX`, counted by the web. */
export const PLAN_SESSION_EDITS_MAX = 10000;
export type PlanSessionRef = { id: string; edits: number };

/** Section 4.8: the `201` of `POST /plan-sessions`. */
export const PlanSessionOpened = z
  .object({ id: z.string().uuid(), openedAt: z.string().datetime() })
  .passthrough();
export type PlanSessionOpened = z.infer<typeof PlanSessionOpened>;

/** Section 2 of the contract: every problem type, its status, title and extra member. */
export const ITINERARY_PROBLEMS = {
  'invalid-json': { status: 400, title: 'Malformed JSON' },
  validation: { status: 400, title: 'Invalid request', extra: 'errors' },
  'idempotency-key-missing': { status: 400, title: 'Idempotency-Key required' },
  unauthenticated: { status: 401, title: 'Authentication required' },
  'itinerary-not-found': { status: 404, title: 'Itinerary not found' },
  'trip-not-found': { status: 404, title: 'Trip not found' },
  'profile-not-found': { status: 404, title: 'Profile not found' },
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  'body-too-large': { status: 413, title: 'Request body too large' },
  'unsupported-media-type': { status: 415, title: 'Unsupported media type' },
  'itinerary-conflict': { status: 409, title: 'Itinerary changed', extra: 'current' },
  'plan-rejected': {
    status: 422,
    title: 'Plan rejected by the validator',
    extra: 'violations',
  },
  'idempotency-key-reused': { status: 422, title: 'Idempotency-Key reused' },
  internal: { status: 500, title: 'Internal error' },
  'database-unavailable': { status: 503, title: 'Database unavailable' },
} as const satisfies Record<string, { status: number; title: string; extra?: string }>;
export type ItineraryProblemSlug = keyof typeof ITINERARY_PROBLEMS;

/**
 * Not an api shape: the last agent result of the web's Itinerary wizard, kept in the tab's
 * sessionStorage so "Sửa yêu cầu" or a reload can go back to it without running the agent
 * again. Parsed on every read, since storage is input like any other.
 */
export const WizardResume = z.object({
  values: z.object({
    day: z.string(),
    start: z.string(),
    end: z.string(),
    origin: z.string(),
    who: z.enum(['solo', 'group']),
    groupSize: z.number(),
    /** Số ngày của chuyến; thiếu (bản giữ từ trước khi có chuyến nhiều ngày) là 1. */
    days: DayCount.optional(),
    budgetTotalVnd: Vnd,
    lowestCapVnd: Vnd,
    interests: z.array(z.string()),
    mode: z.enum(['agent', 'manual']),
  }),
  offer: z.object({
    conversationId: z.string(),
    text: z.string(),
    request: TripRequest,
    candidates: z.array(Candidate),
    warnings: z.array(z.string()),
    /** Agent.md 4.1: the scoring turn hit a limit. Absent in a resume kept before 14 Dec 2026. */
    limitReached: z.boolean().optional(),
  }),
  choices: z.record(z.string(), z.enum(['pinned', 'dropped'])),
  review: z
    .object({
      chosen: z.object({
        placeIds: z.array(z.string()),
        pinnedIds: z.array(z.string()),
        droppedIds: z.array(z.string()),
      }),
      plan: ScheduleReply,
    })
    .optional(),
  /** Các ngày trước của chuyến đã chốt, theo thứ tự; `offer` là ngày kế tiếp. */
  done: z
    .array(
      z.object({
        conversationId: z.string(),
        request: TripRequest,
        plan: ScheduleReply,
      }),
    )
    .max(ITINERARY_DAYS_MAX - 1)
    .optional(),
});
export type WizardResume = z.infer<typeof WizardResume>;
