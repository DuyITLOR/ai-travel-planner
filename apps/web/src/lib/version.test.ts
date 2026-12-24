import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';
import { VERSION_REVALIDATE_S, apiVersion } from './version';

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const health = (commit: string) =>
  new Response(JSON.stringify({ status: 'ok', uptimeSec: 5, commit, db: 'connected' }), {
    status: 200,
  });

describe('apiVersion', () => {
  it('reads the short commit of /health with a timeout and a 60 s cache', async () => {
    fetchMock.mockResolvedValueOnce(health('d4c65b7a1f2e3d4c5b6a'));
    expect(await apiVersion()).toBe('d4c65b7');
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/health`);
    expect(init).toMatchObject({ method: 'GET', next: { revalidate: VERSION_REVALIDATE_S } });
    expect(init?.signal).toBeInstanceOf(AbortSignal);
    expect(init?.cache).toBeUndefined();
  });

  it('is null when the api is down, slow, or answers something else', async () => {
    fetchMock.mockRejectedValueOnce(new DOMException('timed out', 'TimeoutError'));
    expect(await apiVersion()).toBeNull();
    fetchMock.mockResolvedValueOnce(new Response('{}', { status: 503 }));
    expect(await apiVersion()).toBeNull();
    fetchMock.mockResolvedValueOnce(new Response('{"status":"down"}', { status: 200 }));
    expect(await apiVersion()).toBeNull();
    fetchMock.mockResolvedValueOnce(health('  '));
    expect(await apiVersion()).toBeNull();
  });
});
