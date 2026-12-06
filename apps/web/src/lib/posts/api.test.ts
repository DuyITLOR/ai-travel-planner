import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
let session: { access_token: string } | null = { access_token: 'tok' };
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({ auth: { getSession: async () => ({ data: { session } }) } }),
}));

const { ApiProblem, deletePostApi, fetchFeed, setLikeApi } = await import('./api');

const fetchMock = vi.fn();
beforeEach(() => {
  session = { access_token: 'tok' };
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

describe('posts api client', () => {
  it('gửi token của phiên và query của bộ lọc', async () => {
    fetchMock.mockResolvedValue(json({ posts: [], nextBefore: null }));
    await fetchFeed('photos', '2026-12-01T07:00:00.000000Z');
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`${API_URL}/posts?filter=photos&before=2026-12-01T07%3A00%3A00.000000Z`);
    expect(init.headers).toEqual({ authorization: 'Bearer tok' });
  });

  it('khách: không gửi Authorization', async () => {
    session = null;
    fetchMock.mockResolvedValue(json({ posts: [], nextBefore: null }));
    await fetchFeed('all');
    expect(fetchMock.mock.calls[0]![1].headers).toEqual({});
    expect(fetchMock.mock.calls[0]![0]).toBe(`${API_URL}/posts`);
  });

  it('lỗi api thành ApiProblem có slug và các trường sai', async () => {
    fetchMock.mockResolvedValue(
      json(
        {
          type: 'https://atp.example/problems/validation',
          title: 'Invalid request',
          status: 400,
          detail: '1 field is invalid.',
          errors: [{ pointer: '/placeId', detail: 'no place with this id' }],
        },
        400,
      ),
    );
    const err = await fetchFeed('all').catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 400, slug: 'validation', pointers: ['/placeId'] });
  });

  it('response sai hình dạng thì ném lỗi, không đưa dữ liệu hỏng lên trang', async () => {
    fetchMock.mockResolvedValue(json({ posts: [{ id: 1 }], nextBefore: null }));
    await expect(fetchFeed('all')).rejects.toThrow();
  });

  it('thích là PUT, bỏ thích là DELETE; 204 không cần body', async () => {
    fetchMock.mockResolvedValue(new Response(null, { status: 204 }));
    await setLikeApi('p', true);
    await setLikeApi('p', false);
    expect(fetchMock.mock.calls.map((c) => c[1].method)).toEqual(['PUT', 'DELETE']);
  });

  it('xoá bài trả về đường dẫn ảnh', async () => {
    fetchMock.mockResolvedValue(json({ imagePaths: ['u/x.jpg', 'u/y.png'], imagePath: 'u/x.jpg' }));
    await expect(deletePostApi('p')).resolves.toEqual(['u/x.jpg', 'u/y.png']);
  });
});
