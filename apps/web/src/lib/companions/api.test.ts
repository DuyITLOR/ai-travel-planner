import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { ApiProblem } = await import('@/lib/api-server');
const { fetchBlocks, fetchSuggestions, reportApi, searchCompanions, setBlockedApi, setPublicApi } =
  await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const USER = '0b7e1d2c-1111-4222-8333-944455556666';

const suggestion = {
  userId: USER,
  displayName: 'Minh',
  bio: null,
  avatarPath: null,
  score: 82,
  sharedInterests: ['culture'],
  pace: 'moderate',
  dailyBudget: null,
  reasons: ['interests', 'pace'],
};

function lastCall() {
  const [url, init] = fetchMock.mock.calls.at(-1)!;
  return { url, init };
}

describe('companions api client', () => {
  it('đọc gợi ý: GET kèm token, parse bằng schema', async () => {
    const body = { state: 'ok', isPublic: true, items: [suggestion], scoredBy: 'model' };
    fetchMock.mockResolvedValue(json(body));
    await expect(fetchSuggestions()).resolves.toEqual(body);
    const { url, init } = lastCall();
    expect(url).toBe(`${API_URL}/companions/suggestions`);
    expect(init.method).toBe('GET');
    expect(init.headers).toEqual({ authorization: 'Bearer tok' });
    expect(init.cache).toBe('no-store');
  });

  it('từ chối response có điểm ngoài 0–100', async () => {
    fetchMock.mockResolvedValue(
      json({ state: 'ok', isPublic: true, items: [{ ...suggestion, score: 101 }], scoredBy: null }),
    );
    await expect(fetchSuggestions()).rejects.toThrow();
  });

  it('tìm theo tên: q được mã hoá trong URL, kết quả không cần điểm', async () => {
    const match = {
      userId: USER,
      displayName: 'Tuấn & Kiệt',
      bio: null,
      avatarPath: null,
      sharedInterests: [],
      pace: null,
      dailyBudget: null,
      reasons: [],
    };
    const body = { state: 'ok', isPublic: true, items: [match], hasMore: false };
    fetchMock.mockResolvedValue(json(body));
    await expect(searchCompanions('Tuấn & 100%#?q=x')).resolves.toEqual(body);
    const { url, init } = lastCall();
    expect(init.method).toBe('GET');
    expect(url.startsWith(`${API_URL}/companions/search?q=`)).toBe(true);
    const sent = new URL(url);
    expect([...sent.searchParams]).toEqual([['q', 'Tuấn & 100%#?q=x']]);
    expect(sent.hash).toBe('');
  });

  it('bật công khai: PUT /me/companion với isPublic', async () => {
    fetchMock.mockResolvedValue(json({ isPublic: true }));
    await expect(setPublicApi(true)).resolves.toEqual({ isPublic: true });
    const { url, init } = lastCall();
    expect(url).toBe(`${API_URL}/me/companion`);
    expect(init.method).toBe('PUT');
    expect(JSON.parse(init.body)).toEqual({ isPublic: true });
  });

  it('chặn là PUT, bỏ chặn là DELETE trả 204', async () => {
    fetchMock.mockResolvedValue(
      json({ userId: USER, displayName: 'Minh', blockedAt: '2026-12-18T05:20:11.000Z' }),
    );
    await setBlockedApi(USER, true);
    expect(lastCall().url).toBe(`${API_URL}/me/blocks/${USER}`);
    expect(lastCall().init.method).toBe('PUT');
    expect(lastCall().init.body).toBeUndefined();

    fetchMock.mockResolvedValue(new Response(null, { status: 204 }));
    await setBlockedApi(USER, false);
    expect(lastCall().init.method).toBe('DELETE');
  });

  it('danh sách đã chặn', async () => {
    fetchMock.mockResolvedValue(json({ items: [] }));
    await expect(fetchBlocks()).resolves.toEqual({ items: [] });
    expect(lastCall().url).toBe(`${API_URL}/me/blocks`);
  });

  it('báo cáo: PUT lý do và ghi chú; id được mã hoá trên đường dẫn', async () => {
    fetchMock.mockResolvedValue(
      json({ userId: USER, reason: 'spam', detail: null, updatedAt: '2026-12-18T05:20:11.000Z' }),
    );
    await reportApi(USER, 'spam', null);
    expect(lastCall().url).toBe(`${API_URL}/me/reports/${USER}`);
    expect(JSON.parse(lastCall().init.body)).toEqual({ reason: 'spam', detail: null });

    await reportApi('../me/companion', 'spam', null).catch(() => undefined);
    expect(lastCall().url).toBe(`${API_URL}/me/reports/..%2Fme%2Fcompanion`);
  });

  it('lỗi của api thành ApiProblem theo type', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/profile-not-found',
          title: 'Profile not found',
          status: 404,
          detail: 'Save a travel profile before making it public.',
        },
        404,
      ),
    );
    const err = await setPublicApi(true).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 404, slug: 'profile-not-found' });
  });
});
