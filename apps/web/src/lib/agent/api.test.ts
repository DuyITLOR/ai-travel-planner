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
  it('suggest: POST with the session token, a JSON body and the abort signal', async () => {
    fetchMock.mockResolvedValue(json({ kind: 'question', text: 'Ngày nào?' }));
    const controller = new AbortController();
    const messages = [{ role: 'user' as const, text: 'Mai đi 4 người' }];

    // An api older than `questions` (contract 4.1, 04 Dec 2026) still parses, with none.
    await expect(suggest(messages, controller.signal)).resolves.toEqual({
      kind: 'question',
      text: 'Ngày nào?',
      questions: [],
      context: null,
      conversationId: null,
    });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/agent/suggest`);
    expect(init.method).toBe('POST');
    expect(init.headers).toEqual({
      authorization: 'Bearer tok',
      'content-type': 'application/json',
    });
    expect(JSON.parse(init.body)).toEqual({ messages });
    expect(init.signal).toBe(controller.signal);
  });

  it('suggest: a question with options parses with its questions', async () => {
    const questions = [
      {
        id: 'people',
        text: 'Nhóm bạn đi mấy người?',
        options: ['1 người', '2 người', '4 người', '6 người'],
        multiple: false,
      },
    ];
    fetchMock.mockResolvedValue(json({ kind: 'question', text: 'Mấy người?', questions }));
    await expect(suggest([{ role: 'user', text: 'Đi bảo tàng' }])).resolves.toEqual({
      kind: 'question',
      text: 'Mấy người?',
      questions,
      context: null,
      conversationId: null,
    });
    fetchMock.mockResolvedValue(
      json({ kind: 'question', text: 'x', questions: [{ ...questions[0], options: [''] }] }),
    );
    await expect(suggest([{ role: 'user', text: 'a' }])).rejects.toThrow();
  });

  it('schedule: sends the request and the kept place ids, parses the reply', async () => {
    fetchMock.mockResolvedValue(json(reply));
    await expect(schedule(request, ['p001'])).resolves.toMatchObject({ complete: true });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/agent/schedule`);
    expect(JSON.parse(init.body)).toEqual({ request, placeIds: ['p001'] });
  });

  it('without a session no Authorization header is sent (the api answers 401)', async () => {
    session = null;
    fetchMock.mockResolvedValue(json({ kind: 'question', text: 'x' }));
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
    const err = await schedule(request, ['p001', 'p999']).catch((e: unknown) => e);
    expect(err).toMatchObject({
      status: 400,
      slug: 'validation',
      pointers: ['/placeIds/1'],
      detail: '1 field is invalid.',
    });
  });

  it('a response that breaks the schema throws instead of reaching the page', async () => {
    fetchMock.mockResolvedValue(json({ ...reply, cost: { ...reply.cost, perPersonVnd: 60000.5 } }));
    await expect(schedule(request, ['p001'])).rejects.toThrow();
    fetchMock.mockResolvedValue(json({ kind: 'chat', text: 'hi' }));
    await expect(suggest([{ role: 'user', text: 'a' }])).rejects.toThrow();
  });
});
