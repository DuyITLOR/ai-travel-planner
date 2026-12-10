import { z } from 'zod';
import { AgentStop, AgentViolation, Candidate, ScheduleReply, TripRequest } from './agent';
import { Vnd } from './plan';

/**
 * Shapes of `/itineraries` (docs/contract/itineraries.md): a saved one-day schedule, built by
 * the agent or by hand. Matches the views in apps/api/src/itineraries/model.rs;
 * `itinerary.test.ts` checks this file against the contract.
 */

/** Section 3.2. Same limits as the constants in apps/api/src/itineraries/model.rs. */
export const ITINERARY_TITLE_MAX = 80;
export const ITINERARY_ORIGIN_MAX = 120;
export const ITINERARY_NOTE_MAX = 200;
export const ITINERARY_STOPS_MAX = 12;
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

/** Section 3.1. */
export const Itinerary = z
  .object({
    id: z.string().uuid(),
    title: z.string(),
    source: z.string(),
    conversationId: z.string().uuid().nullable(),
    origin: z.string().nullable(),
    request: TripRequest,
    stops: z.array(ItineraryStop),
    cost: Cost,
    violations: z.array(AgentViolation),
    complete: z.boolean(),
    createdAt: Timestamp,
    updatedAt: Timestamp,
  })
  .passthrough();
export type Itinerary = z.infer<typeof Itinerary>;

/** Section 3.3: the `200` of `POST /itineraries/check`. */
export const ItineraryCheck = z
  .object({
    stops: z.array(AgentStop),
    cost: Cost,
    violations: z.array(AgentViolation),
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
    stopCount: z.number().int().min(0),
    updatedAt: Timestamp,
  })
  .passthrough();
export type ItinerarySummary = z.infer<typeof ItinerarySummary>;

/** The `200` of section 4.3. */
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

/** Section 3.2: the body of `POST /itineraries` and `PUT /itineraries/{id}`. */
export type ItineraryInput = {
  title: string;
  source: ItinerarySource;
  conversationId: string | null;
  origin: string | null;
  request: TripRequest;
  stops: ItineraryStopInput[];
};

/** Section 2 of the contract: every problem type, its status, title and extra member. */
export const ITINERARY_PROBLEMS = {
  'invalid-json': { status: 400, title: 'Malformed JSON' },
  validation: { status: 400, title: 'Invalid request', extra: 'errors' },
  unauthenticated: { status: 401, title: 'Authentication required' },
  'itinerary-not-found': { status: 404, title: 'Itinerary not found' },
  'profile-not-found': { status: 404, title: 'Profile not found' },
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  'body-too-large': { status: 413, title: 'Request body too large' },
  'unsupported-media-type': { status: 415, title: 'Unsupported media type' },
  'plan-rejected': {
    status: 422,
    title: 'Plan rejected by the validator',
    extra: 'violations',
  },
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
});
export type WizardResume = z.infer<typeof WizardResume>;
