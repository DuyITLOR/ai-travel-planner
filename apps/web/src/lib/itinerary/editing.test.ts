import { readFileSync } from 'node:fs';
import { PLAN_SESSION_EDITS_MAX } from '@atp/shared';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL, ApiProblem } from '@/lib/api';
import { PlanSessionTracker, conflictMessage, conflictOf } from './editing';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/client', () => ({
  supabaseBrowser: () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { apiCall } = await import('@/lib/api');
const { checkItinerary, createItinerary, openPlanSession, replaceItinerary } =
  await import('./api');

const contract = readFileSync(
  new URL('../../../../../docs/contract/itineraries.md', import.meta.url),
  'utf8',
);
/** Ví dụ Itinerary của mục 3.1. */
const example = JSON.parse(
  /```json\n([\s\S]*?)\n```/.exec(contract.slice(contract.indexOf('### 3.1')))?.[1] ?? '{}',
) as Record<string, unknown>;

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status: number) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': status >= 400 ? 'application/problem+json' : 'application/json' },
  });

const sentBody = () => JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body)) as unknown;

describe('PlanSessionTracker', () => {
  it('sends nothing until the session is open, then the id with the edits counted', () => {
    const s = new PlanSessionTracker();
    s.edit();
    expect(s.ref()).toBeUndefined();
    s.opened('9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d');
    s.edit();
    s.edit();
    expect(s.ref()).toEqual({ id: '9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d', edits: 2 });
  });

  it('never counts past the contract limit', () => {
    const s = new PlanSessionTracker();
    s.opened('9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d');
    for (let i = 0; i < PLAN_SESSION_EDITS_MAX + 5; i += 1) s.edit();
    expect(s.ref()?.edits).toBe(PLAN_SESSION_EDITS_MAX);
  });
});

describe('409 itinerary-conflict (itineraries.md 4.5)', () => {
  const current = { ...example, version: 3, updatedBy: { userId: example.id, displayName: 'An' } };

  it('reads `current` off the problem the api sent', async () => {
    fetchMock.mockResolvedValueOnce(
      json(
        {
          type: 'https://atp.example/problems/itinerary-conflict',
          title: 'Itinerary changed',
          status: 409,
          detail: 'x',
          current,
        },
        409,
      ),
    );
    const error = await apiCall('PUT', '/itineraries/x', null).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiProblem);
    expect(conflictOf(error)?.version).toBe(3);
  });

  it('is null for another problem or a `current` the schema rejects', () => {
    expect(conflictOf(new ApiProblem(404, 'itinerary-not-found'))).toBeNull();
    expect(
      conflictOf(new ApiProblem(409, 'itinerary-conflict', [], '', { current: {} })),
    ).toBeNull();
    expect(conflictOf(new Error('x'))).toBeNull();
  });

  it('names who saved, the version and the Vietnam time', () => {
    const parsed = conflictOf(
      new ApiProblem(409, 'itinerary-conflict', [], '', {
        current: { ...current, updatedAt: '2026-12-23T09:05:00.000Z' },
      }),
    );
    expect(parsed).not.toBeNull();
    if (!parsed) return;
    expect(conflictMessage(parsed)).toBe(
      'An vừa lưu bản mới (phiên bản 3) lúc 16:05. Thay đổi của bạn chưa được lưu.',
    );
    expect(conflictMessage({ ...parsed, updatedBy: null })).toMatch(/^Một thành viên khác vừa/);
  });
});

describe('requests with a session or a version', () => {
  const input = { title: 'Cà phê' } as unknown as Parameters<typeof createItinerary>[0];
  const session = { id: '9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d', edits: 4 };

  it('POST /plan-sessions sends the mode with the token', async () => {
    fetchMock.mockResolvedValueOnce(
      json({ id: session.id, openedAt: '2026-12-23T09:00:00.123Z' }, 201),
    );
    const opened = await openPlanSession('manual');
    expect(opened.id).toBe(session.id);
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/plan-sessions`);
    expect(init).toMatchObject({ method: 'POST', headers: { authorization: 'Bearer tok' } });
    expect(sentBody()).toEqual({ mode: 'manual' });
  });

  it('a save carries the session; a replace carries the version read', async () => {
    fetchMock.mockResolvedValue(json({}, 500));
    await createItinerary(input, 'key-1', session).catch(() => undefined);
    expect(sentBody()).toEqual({ title: 'Cà phê', session });

    fetchMock.mockClear();
    await replaceItinerary('abc', input, 7).catch(() => undefined);
    expect(fetchMock.mock.calls[0]?.[0]).toBe(`${API_URL}/itineraries/abc`);
    expect(sentBody()).toEqual({ title: 'Cà phê', version: 7 });
  });

  it('a check sends only the session id', async () => {
    fetchMock.mockResolvedValue(json({}, 500));
    const request = { day: '2026-12-12' } as unknown as Parameters<typeof checkItinerary>[0];
    await checkItinerary(request, [[]], undefined, session).catch(() => undefined);
    expect(sentBody()).toEqual({ request, days: [{ stops: [] }], session: { id: session.id } });
  });
});
