import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL, ApiProblem } from '@/lib/api';
import { routePlaceIds } from '@/lib/itinerary/route';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/client', () => ({
  supabaseBrowser: () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { fetchDirections } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200, type = 'application/json') =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': type } });

const directions = {
  places: ['p001', 'p004'],
  distanceM: 5230,
  durationS: 840,
  coordinates: [
    [106.69921, 10.77965],
    [106.69523, 10.77711],
  ],
};

describe('fetchDirections (docs/contract/directions.md 4.1)', () => {
  it('sends GET /directions with the ids in order and the access token', async () => {
    fetchMock.mockResolvedValueOnce(json(directions));
    const controller = new AbortController();

    await expect(fetchDirections(['p001', 'p004'], controller.signal)).resolves.toEqual(directions);

    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/directions?places=p001,p004`);
    expect(init).toMatchObject({
      method: 'GET',
      headers: { authorization: 'Bearer tok' },
      signal: controller.signal,
    });
  });

  it('rejects a response the schema does not accept', async () => {
    fetchMock.mockResolvedValueOnce(json({ ...directions, distanceM: 5230.5 }));
    await expect(fetchDirections(['p001', 'p004'])).rejects.toThrow();

    fetchMock.mockResolvedValueOnce(json({ ...directions, coordinates: [[200, 10.7]] }));
    await expect(fetchDirections(['p001', 'p004'])).rejects.toThrow();
  });

  it('throws an ApiProblem with the slug on 503 directions-unavailable', async () => {
    fetchMock.mockResolvedValueOnce(
      json(
        {
          type: 'https://atp.example/problems/directions-unavailable',
          title: 'Directions unavailable',
          status: 503,
          detail: 'The road route cannot be fetched right now. Try again later.',
        },
        503,
        'application/problem+json',
      ),
    );
    const error = await fetchDirections(['p001', 'p004']).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiProblem);
    expect(error).toMatchObject({ status: 503, slug: 'directions-unavailable' });
  });
});

describe('routePlaceIds', () => {
  it('keeps the order and merges the same id twice in a row', () => {
    expect(routePlaceIds([{ placeId: 'p001' }, { placeId: 'p004' }])).toEqual(['p001', 'p004']);
    expect(routePlaceIds([{ placeId: 'p001' }, { placeId: 'p001' }, { placeId: 'p004' }])).toEqual([
      'p001',
      'p004',
    ]);
    expect(routePlaceIds([{ placeId: 'p001' }, { placeId: 'p004' }, { placeId: 'p001' }])).toEqual([
      'p001',
      'p004',
      'p001',
    ]);
    expect(routePlaceIds([])).toEqual([]);
  });
});
