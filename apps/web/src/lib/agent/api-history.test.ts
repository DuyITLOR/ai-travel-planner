import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL, ApiProblem } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/client', () => ({
  supabaseBrowser: () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { conversation, conversations, schedule, suggest } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const ID = '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77';
const at = '2026-12-05T02:14:09.512Z';
const request = {
  day: '2026-12-05',
  start: '09:00',
  end: '21:00',
  people: 4,
  budgetPerPersonVnd: 500000,
  interests: [],
};
const plan = {
  text: 'Lịch 0 điểm.',
  stops: [],
  cost: { perPersonVnd: 0, people: 4, totalVnd: 0, budgetPerPersonVnd: 500000 },
  violations: [],
  complete: true,
  warnings: [],
};
const messages = [{ role: 'user' as const, text: 'Mai đi' }];
const sentBody = () => JSON.parse(fetchMock.mock.calls[0]![1].body) as Record<string, unknown>;

describe('agent api client: chat history (sections 4.1, 4.2, 4.6, 4.7)', () => {
  it('suggest sends conversationId and answers only when they are set', async () => {
    // A new Response per call: a body can be read once.
    fetchMock.mockImplementation(async () =>
      json({ kind: 'question', text: 'x', conversationId: ID }),
    );
    await suggest(messages, undefined, { conversationId: null, answers: [] });
    expect(sentBody()).toEqual({ messages });

    fetchMock.mockClear();
    const answers = [{ question: 'Mấy người?', answer: '4 người' }];
    await suggest(messages, undefined, { conversationId: ID, answers });
    expect(sentBody()).toEqual({ messages, conversationId: ID, answers });
  });

  it('suggest returns the conversationId of the reply, null when the turn was not saved', async () => {
    fetchMock.mockResolvedValue(json({ kind: 'question', text: 'x', conversationId: ID }));
    await expect(suggest(messages)).resolves.toMatchObject({ conversationId: ID });
    fetchMock.mockResolvedValue(json({ kind: 'question', text: 'x', conversationId: null }));
    await expect(suggest(messages)).resolves.toMatchObject({ conversationId: null });
  });

  it('schedule sends conversationId only when it is set', async () => {
    fetchMock.mockImplementation(async () => json(plan));
    await schedule(request, ['p001'], undefined, null);
    expect(sentBody()).toEqual({ request, placeIds: ['p001'] });
    fetchMock.mockClear();
    await schedule(request, ['p001'], undefined, ID);
    expect(sentBody()).toEqual({ request, placeIds: ['p001'], conversationId: ID });
  });

  it('conversations: GET with the token, parsed with its schema', async () => {
    const list = { conversations: [{ id: ID, title: 'Mai đi', updatedAt: at }] };
    fetchMock.mockResolvedValue(json(list));
    await expect(conversations()).resolves.toEqual(list);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/agent/conversations`);
    expect(init.method).toBe('GET');
    expect(init.body).toBeUndefined();
    expect(init.headers).toEqual({ authorization: 'Bearer tok' });

    fetchMock.mockResolvedValue(json({ conversations: [{ id: 'x', title: 'a', updatedAt: at }] }));
    await expect(conversations()).rejects.toThrow();
  });

  it('conversation: GET one by id, the id encoded into the path', async () => {
    const body = {
      id: ID,
      title: 'Mai đi',
      messages: [{ role: 'user', kind: 'text', text: 'Mai đi', payload: null, createdAt: at }],
    };
    fetchMock.mockResolvedValue(json(body));
    await expect(conversation(ID)).resolves.toEqual(body);
    expect(fetchMock.mock.calls[0]![0]).toBe(`${API_URL}/agent/conversations/${ID}`);

    fetchMock.mockClear();
    fetchMock.mockResolvedValue(json(body));
    await conversation('a/b?c');
    expect(fetchMock.mock.calls[0]![0]).toBe(`${API_URL}/agent/conversations/a%2Fb%3Fc`);
  });

  it('404 conversation-not-found becomes an ApiProblem with that slug', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/conversation-not-found',
          title: 'Conversation not found',
          status: 404,
          detail: 'You have no conversation with this id.',
        },
        404,
      ),
    );
    const err = await conversation(ID).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 404, slug: 'conversation-not-found' });
  });
});
