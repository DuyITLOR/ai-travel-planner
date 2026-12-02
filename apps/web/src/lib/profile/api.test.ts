import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
let session: { access_token: string } | null = { access_token: 'tok' };
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({ auth: { getSession: async () => ({ data: { session } }) } }),
}));

const { ApiProblem } = await import('@/lib/api-server');
const { fetchTravelProfile, putTravelProfile } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  session = { access_token: 'tok' };
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const saved = {
  interests: ['culture', 'cafe'],
  pace: 'moderate',
  dailyBudget: '300k_500k',
  freeTimes: ['saturday'],
  updatedAt: '2026-12-02T03:15:20.123Z',
};

describe('travel profile api client', () => {
  it('đọc hồ sơ: GET kèm token của phiên, không cache', async () => {
    fetchMock.mockResolvedValue(json(saved));
    await expect(fetchTravelProfile()).resolves.toEqual(saved);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/me/travel-profile`);
    expect(init.method).toBe('GET');
    expect(init.headers).toEqual({ authorization: 'Bearer tok' });
    expect(init.body).toBeUndefined();
    expect(init.cache).toBe('no-store');
  });

  it('lưu hồ sơ: PUT đủ bốn trường dưới dạng JSON', async () => {
    fetchMock.mockResolvedValue(json(saved));
    const input = {
      interests: ['culture', 'cafe'],
      pace: 'moderate',
      dailyBudget: null,
      freeTimes: [],
    } as const;
    await putTravelProfile({ ...input, interests: [...input.interests], freeTimes: [] });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/me/travel-profile`);
    expect(init.method).toBe('PUT');
    expect(init.headers).toEqual({
      authorization: 'Bearer tok',
      'content-type': 'application/json',
    });
    expect(JSON.parse(init.body)).toEqual(input);
  });

  it('hết phiên: không gửi Authorization, 401 của api thành ApiProblem', async () => {
    session = null;
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/unauthenticated',
          title: 'Authentication required',
          status: 401,
          detail: 'Send a Supabase access token.',
        },
        401,
      ),
    );
    const err = await fetchTravelProfile().catch((e: unknown) => e);
    expect(fetchMock.mock.calls[0]![1].headers).toEqual({});
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 401, slug: 'unauthenticated', pointers: [] });
  });

  it('lỗi validation mang theo các trường sai', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/validation',
          title: 'Invalid request',
          status: 400,
          detail: '2 fields are invalid.',
          errors: [
            { pointer: '/interests/1', detail: 'must be one of …' },
            { pointer: '/pace', detail: 'must be null or one of …' },
          ],
        },
        400,
      ),
    );
    const err = await putTravelProfile({
      interests: [],
      pace: null,
      dailyBudget: null,
      freeTimes: [],
    }).catch((e: unknown) => e);
    expect(err).toMatchObject({ slug: 'validation', pointers: ['/interests/1', '/pace'] });
  });

  it('lỗi không phải problem document (vd. 502 của proxy) vẫn là ApiProblem theo status', async () => {
    fetchMock.mockResolvedValue(new Response('Bad Gateway', { status: 502 }));
    const err = await fetchTravelProfile().catch((e: unknown) => e);
    expect(err).toMatchObject({ status: 502, slug: 'internal' });
  });

  it('response sai hình dạng thì ném lỗi, không đưa dữ liệu hỏng lên form', async () => {
    fetchMock.mockResolvedValue(json({ interests: 'cafe', pace: null }));
    await expect(fetchTravelProfile()).rejects.toThrow();
  });
});
