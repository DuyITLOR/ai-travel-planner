import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { ApiProblem } = await import('@/lib/api-server');
const { fetchConversations, fetchThread, sendMessageApi, sendTripInviteApi } =
  await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const USER = '0b7e1d2c-1111-4222-8333-944455556666';
const TRIP = '7a3e9c10-55b2-4d7e-9f00-3c2b1a0d9e8f';

const user = { userId: USER, displayName: 'Minh', avatarPath: null };
const message = {
  id: 42,
  senderId: ME,
  isMine: true,
  kind: 'text',
  body: 'chào',
  tripInvite: null,
  createdAt: '2026-12-19T05:20:11.000Z',
};

function lastCall() {
  const [url, init] = fetchMock.mock.calls.at(-1)!;
  return { url, init };
}

describe('messages api client', () => {
  it('danh sách cuộc trò chuyện: GET kèm token, parse bằng schema', async () => {
    const body = { conversations: [{ user, lastMessage: message }] };
    fetchMock.mockResolvedValue(json(body));
    await expect(fetchConversations()).resolves.toEqual(body);
    const { url, init } = lastCall();
    expect(url).toBe(`${API_URL}/messages`);
    expect(init.method).toBe('GET');
    expect(init.headers).toEqual({ authorization: 'Bearer tok' });
    expect(init.cache).toBe('no-store');
  });

  it('đọc một cuộc, có và không có before; id được mã hoá', async () => {
    fetchMock.mockResolvedValue(json({ user, messages: [message], hasMore: false }));
    await expect(fetchThread(USER)).resolves.toMatchObject({ hasMore: false });
    expect(lastCall().url).toBe(`${API_URL}/messages/${USER}`);

    fetchMock.mockResolvedValue(json({ user, messages: [], hasMore: false }));
    await fetchThread(USER, 42);
    expect(lastCall().url).toBe(`${API_URL}/messages/${USER}?before=42`);

    await fetchThread('../trips', 1).catch(() => undefined);
    expect(lastCall().url).toBe(`${API_URL}/messages/..%2Ftrips?before=1`);
  });

  it('gửi tin: POST body JSON', async () => {
    fetchMock.mockResolvedValue(json(message, 201));
    await expect(sendMessageApi(USER, 'chào')).resolves.toEqual(message);
    const { url, init } = lastCall();
    expect(url).toBe(`${API_URL}/messages/${USER}`);
    expect(init.method).toBe('POST');
    expect(init.headers).toEqual({
      authorization: 'Bearer tok',
      'content-type': 'application/json',
    });
    expect(JSON.parse(init.body)).toEqual({ body: 'chào' });
  });

  it('mời vào nhóm: chỉ gửi tripId', async () => {
    const invite = {
      ...message,
      kind: 'trip_invite',
      body: null,
      tripInvite: { tripId: TRIP, tripName: 'Cuối tuần', token: 'abc' },
    };
    fetchMock.mockResolvedValue(json(invite, 201));
    await expect(sendTripInviteApi(USER, TRIP)).resolves.toEqual(invite);
    expect(lastCall().url).toBe(`${API_URL}/messages/${USER}/trip-invite`);
    expect(JSON.parse(lastCall().init.body)).toEqual({ tripId: TRIP });
  });

  it('từ chối response sai hình', async () => {
    fetchMock.mockResolvedValue(json({ ...message, id: '42' }, 201));
    await expect(sendMessageApi(USER, 'chào')).rejects.toThrow();
  });

  it('lỗi của api thành ApiProblem theo type', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/recipient-not-found',
          title: 'Recipient not found',
          status: 404,
          detail: 'You cannot message this user.',
        },
        404,
      ),
    );
    const err = await sendMessageApi(USER, 'chào').catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 404, slug: 'recipient-not-found' });

    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/invite-expired',
          title: 'Invite expired',
          status: 410,
          detail: 'The link expired.',
        },
        410,
      ),
    );
    const expired = await sendTripInviteApi(USER, TRIP).catch((e: unknown) => e);
    expect(expired).toMatchObject({ status: 410, slug: 'invite-expired' });
  });
});
