import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/client', () => ({
  supabaseBrowser: () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { createItinerary } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

describe('createItinerary (docs/contract/itineraries.md 4.2)', () => {
  it('sends the Idempotency-Key it is given with the token and the body', async () => {
    fetchMock.mockResolvedValueOnce(new Response('{}', { status: 500 }));
    const input = { title: 'Cà phê' } as unknown as Parameters<typeof createItinerary>[0];
    await expect(createItinerary(input, 'key-1')).rejects.toThrow();
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/itineraries`);
    expect(init).toMatchObject({
      method: 'POST',
      headers: {
        authorization: 'Bearer tok',
        'content-type': 'application/json',
        'idempotency-key': 'key-1',
      },
      body: JSON.stringify(input),
    });
  });
});
