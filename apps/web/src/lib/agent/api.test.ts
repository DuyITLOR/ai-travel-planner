import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL, ApiProblem } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
let session: { access_token: string } | null = { access_token: 'tok' };
vi.mock('@/lib/supabase/client', () => ({
  supabaseBrowser: () => ({ auth: { getSession: async () => ({ data: { session } }) } }),
}));

const { schedule, suggest } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  session = { access_token: 'tok' };
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const request = {
  day: '2026-12-05',
  start: '09:00',
  end: '21:00',
  people: 4,
  budgetPerPersonVnd: 500000,
  interests: ['bảo tàng'],
};

const accepted = {
  conversationId: '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77',
  messageId: 1042,
  contextLimit: 65536,
};

const chosen = { placeIds: ['p001', 'p091'], pinnedIds: ['p091'], droppedIds: ['p047'] };

const reply = {
  text: 'Lịch 1 điểm, mỗi người khoảng 60.000đ.',
  stops: [
    {
      placeId: 'p001',
      name: 'Bảo tàng Chứng tích Chiến tranh',
      start: '09:00',
      end: '10:30',
      travelMinutesFromPrevious: null,
      items: [{ itemId: 'p001-m1', name: 'Vé', unitPriceVnd: 60000, quantity: 1 }],
      costPerPersonVnd: 60000,
    },
  ],
  cost: { perPersonVnd: 60000, people: 4, totalVnd: 240000, budgetPerPersonVnd: 500000 },
  violations: [],
  complete: true,
  warnings: [],
};

describe('agent api client', () => {
  it('suggest: POST /agent/suggest with the token, the body and the signal, parses the 202', async () => {
    fetchMock.mockResolvedValue(json(accepted, 202));
    const controller = new AbortController();
    const messages = [{ role: 'user' as const, text: 'Mai đi 4 người' }];
    const answers = [{ question: 'Mấy người?', answer: '4 người' }];

    await expect(
      suggest(messages, controller.signal, { conversationId: accepted.conversationId, answers }),
    ).resolves.toEqual(accepted);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/agent/suggest`);
    expect(init.method).toBe('POST');
    expect(init.headers).toEqual({
      authorization: 'Bearer tok',
      'content-type': 'application/json',
    });
    expect(JSON.parse(init.body)).toEqual({
      messages,
      conversationId: accepted.conversationId,
      answers,
    });
    expect(init.signal).toBe(controller.signal);

    fetchMock.mockClear();
    fetchMock.mockResolvedValue(json(accepted, 202));
    await suggest(messages, undefined, { conversationId: null, answers: [] });
    expect(JSON.parse(fetchMock.mock.calls[0]![1].body)).toEqual({ messages });
  });

  it('suggest: tripId is sent only when there is one (agent.md mục 3 "Lượt có nhóm")', async () => {
    const messages = [{ role: 'user' as const, text: 'Mai đi cả nhóm' }];
    const tripId = '7d6c5b4a-3e2f-4a1b-9c8d-7e6f5a4b3c2d';
    fetchMock.mockResolvedValue(json(accepted, 202));
    await suggest(messages, undefined, { tripId });
    expect(JSON.parse(fetchMock.mock.calls[0]![1].body)).toEqual({ messages, tripId });

    fetchMock.mockClear();
    fetchMock.mockResolvedValue(json(accepted, 202));
    await suggest(messages, undefined, { tripId: null });
    expect(JSON.parse(fetchMock.mock.calls[0]![1].body)).toEqual({ messages });
  });

  it('suggest: a 202 that breaks the schema throws; a problem becomes an ApiProblem', async () => {
    fetchMock.mockResolvedValue(
      json({ conversationId: null, messageId: 1042, contextLimit: 65536 }, 202),
    );
    await expect(suggest([{ role: 'user', text: 'a' }])).rejects.toThrow();
    fetchMock.mockResolvedValue(
      json({ conversationId: '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77', messageId: 1.5 }, 202),
    );
    await expect(suggest([{ role: 'user', text: 'a' }])).rejects.toThrow();

    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/database-unavailable',
          title: 'Database unavailable',
          status: 503,
          detail: 'The database is not available right now. Try again later.',
        },
        503,
      ),
    );
    const err = await suggest([{ role: 'user', text: 'a' }]).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 503, slug: 'database-unavailable' });
  });

  it('schedule: POST /agent/schedule with the selection and the conversation, parses the 202', async () => {
    fetchMock.mockResolvedValue(json(accepted, 202));
    const controller = new AbortController();
    await expect(
      schedule(request, chosen, accepted.conversationId, controller.signal),
    ).resolves.toEqual(accepted);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/agent/schedule`);
    expect(init.method).toBe('POST');
    expect(init.headers).toEqual({
      authorization: 'Bearer tok',
      'content-type': 'application/json',
    });
    expect(JSON.parse(init.body)).toEqual({
      request,
      placeIds: ['p001', 'p091'],
      pinnedIds: ['p091'],
      droppedIds: ['p047'],
      conversationId: accepted.conversationId,
    });
    expect(init.signal).toBe(controller.signal);
  });

  it('schedule: a ScheduleReply is no 202 any more, and only the three lists are sent', async () => {
    fetchMock.mockResolvedValue(json(reply));
    await expect(schedule(request, chosen, accepted.conversationId)).rejects.toThrow();
    fetchMock.mockResolvedValue(json(accepted, 202));
    const withExtra = { ...chosen, extra: 1 };
    await schedule(request, withExtra, accepted.conversationId);
    expect(Object.keys(JSON.parse(fetchMock.mock.calls[1]![1].body)).sort()).toEqual([
      'conversationId',
      'droppedIds',
      'pinnedIds',
      'placeIds',
      'request',
    ]);
  });

  it('without a session no Authorization header is sent (the api answers 401)', async () => {
    session = null;
    fetchMock.mockResolvedValue(json(accepted, 202));
    await suggest([{ role: 'user', text: 'a' }]);
    expect(fetchMock.mock.calls[0]![1].headers).toEqual({ 'content-type': 'application/json' });
  });

  it('503 becomes an ApiProblem with slug agent-unavailable and its detail', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/agent-unavailable',
          title: 'The planning agent is unavailable',
          status: 503,
          detail: 'The planning agent cannot be reached right now.',
        },
        503,
      ),
    );
    const err = await suggest([{ role: 'user', text: 'a' }]).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({
      status: 503,
      slug: 'agent-unavailable',
      detail: 'The planning agent cannot be reached right now.',
    });
  });

  it('a 5xx with a type this client does not know is treated as internal', async () => {
    fetchMock.mockResolvedValue(
      json({ type: 'https://atp.example/problems/quota-exceeded', status: 507 }, 507),
    );
    const err = await suggest([{ role: 'user', text: 'a' }]).catch((e: unknown) => e);
    expect(err).toMatchObject({ status: 507, slug: 'internal' });
  });

  it('a 400 keeps its slug, pointers and detail', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/validation',
          title: 'Invalid request',
          status: 400,
          detail: '1 field is invalid.',
          errors: [{ pointer: '/placeIds/1', detail: 'no place with this id' }],
        },
        400,
      ),
    );
    const err = await schedule(
      request,
      { placeIds: ['p001', 'p999'], pinnedIds: [], droppedIds: [] },
      accepted.conversationId,
    ).catch((e: unknown) => e);
    expect(err).toMatchObject({
      status: 400,
      slug: 'validation',
      pointers: ['/placeIds/1'],
      detail: '1 field is invalid.',
    });
  });

  it('a response that breaks the schema throws instead of reaching the page', async () => {
    fetchMock.mockResolvedValue(json({ ...accepted, messageId: 1042.5 }, 202));
    await expect(schedule(request, chosen, accepted.conversationId)).rejects.toThrow();
    fetchMock.mockResolvedValue(json({ kind: 'chat', text: 'hi' }));
    await expect(suggest([{ role: 'user', text: 'a' }])).rejects.toThrow();
  });
});
