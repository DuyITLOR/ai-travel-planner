import { readFileSync } from 'node:fs';
import { WEATHER_DAYS } from '@atp/shared';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from './api';
import { getWeather, saigonToday } from './weather';

const contract = readFileSync(
  new URL('../../../../docs/contract/weather.md', import.meta.url),
  'utf8',
);

/** Ví dụ 200 của contract, ngày cuối lặp cho đủ 14 ngày. */
function weatherBody(): string {
  const json = /```json\n([\s\S]*?)\n```/.exec(contract)?.[1] ?? '{}';
  const body: unknown = JSON.parse(json);
  if (typeof body !== 'object' || body === null || !('days' in body) || !Array.isArray(body.days)) {
    throw new Error('the contract example has no days');
  }
  const days: unknown[] = body.days;
  const last: unknown = days.at(-1);
  const padded = Array.from({ length: WEATHER_DAYS }, (_, i) => {
    const d = days[i] ?? last;
    if (typeof d !== 'object' || d === null) throw new Error('a day is not an object');
    const day = new Date(Date.UTC(2026, 11, 31 + i)).toISOString().slice(0, 10);
    return i < days.length ? d : { ...d, day, holiday: null };
  });
  return JSON.stringify({ ...body, days: padded });
}

function json(body: string, status = 200, type = 'application/json'): Response {
  return new Response(body, { status, headers: { 'content-type': type } });
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('getWeather', () => {
  it('gọi `${API_URL}/weather` bằng GET, có signal, và trả dự báo đã parse', async () => {
    const fetchMock = vi.fn(async (_url: string, _init?: RequestInit) => json(weatherBody()));
    vi.stubGlobal('fetch', fetchMock);

    const weather = await getWeather();
    expect(weather?.days).toHaveLength(WEATHER_DAYS);
    expect(weather?.days[1]?.holiday?.name).toBe('Tết Dương lịch');
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/weather`);
    expect(init?.method).toBe('GET');
    expect(init?.signal).toBeInstanceOf(AbortSignal);
  });

  it('503 weather-unavailable thành null', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const problem = JSON.stringify({
      type: 'https://atp.example/problems/weather-unavailable',
      title: 'Weather unavailable',
      status: 503,
      detail: 'The weather forecast cannot be fetched right now. Try again later.',
    });
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => json(problem, 503, 'application/problem+json')),
    );
    await expect(getWeather()).resolves.toBeNull();
    expect(console.warn).toHaveBeenCalledWith(
      '[weather] load forecast failed: 503 weather-unavailable',
    );
  });

  it('body sai schema thành null', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => json(JSON.stringify({ days: [] }))),
    );
    await expect(getWeather()).resolves.toBeNull();
  });

  it('body không phải JSON thành null', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => json('<html>Bad gateway</html>')),
    );
    await expect(getWeather()).resolves.toBeNull();
  });

  it('hết giờ chờ (abort) thành null', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new DOMException('The operation timed out.', 'TimeoutError');
      }),
    );
    await expect(getWeather()).resolves.toBeNull();
  });
});

describe('saigonToday', () => {
  it('23:40 giờ Sài Gòn vẫn là hôm đó, 00:10 đã là hôm sau', () => {
    expect(saigonToday(new Date('2026-12-30T16:40:00Z'))).toBe('2026-12-30');
    expect(saigonToday(new Date('2026-12-30T17:10:00Z'))).toBe('2026-12-31');
  });
});
