import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { WEATHER_DAYS, WEATHER_PROBLEMS, Weather } from './weather';

const contract = readFileSync(
  new URL('../../../docs/contract/weather.md', import.meta.url),
  'utf8',
);

type Json = Record<string, unknown>;

function isObject(v: unknown): v is Json {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** Ví dụ 200 ở mục 3 của contract (chỉ ghi 2 ngày). */
function example(): Json {
  const json = /```json\n([\s\S]*?)\n```/.exec(contract)?.[1];
  expect(json).toBeDefined();
  const parsed: unknown = JSON.parse(json ?? '');
  if (!isObject(parsed)) throw new Error('the example is not an object');
  return parsed;
}

/** `YYYY-MM-DD` cộng `n` ngày, tính trên lịch (UTC), không theo múi giờ của máy. */
function addDays(day: string, n: number): string {
  const [y = 0, m = 1, d = 1] = day.split('-').map(Number);
  return new Date(Date.UTC(y, m - 1, d + n)).toISOString().slice(0, 10);
}

/** Ví dụ trong contract, ngày cuối lặp lại cho đủ 14 ngày liên tiếp như response thật. */
function fullExample(): Json {
  const body = example();
  const days = Array.isArray(body.days) ? body.days.filter(isObject) : [];
  const first = days[0];
  const last = days.at(-1);
  if (!first || !last) throw new Error('the example has no days');
  const start = String(first.day);
  const padded = [
    ...days,
    ...Array.from({ length: WEATHER_DAYS - days.length }, (_, i) => ({
      ...last,
      holiday: null,
      day: addDays(start, days.length + i),
    })),
  ];
  return { ...body, days: padded };
}

/** Ví dụ đủ 14 ngày, ngày đầu sửa theo `patch`. */
function withFirstDay(patch: Json): Json {
  const body = fullExample();
  const days = Array.isArray(body.days) ? body.days.filter(isObject) : [];
  return { ...body, days: days.map((d, i) => (i === 0 ? { ...d, ...patch } : d)) };
}

/** Ví dụ đủ 14 ngày, ngày đầu bỏ trường `key`. */
function withoutFirstDayKey(key: string): Json {
  const body = fullExample();
  const days = Array.isArray(body.days) ? body.days.filter(isObject) : [];
  return {
    ...body,
    days: days.map((d, i) =>
      i === 0 ? Object.fromEntries(Object.entries(d).filter(([k]) => k !== key)) : d,
    ),
  };
}

describe('WEATHER_PROBLEMS', () => {
  it('khớp bảng lỗi ở mục 2 của contract', () => {
    const rows = contract
      .split('\n')
      .map((line) => /^\| `([a-z-]+)`\s*\| (\d{3})\s*\| ([^|]+?)\s*\|/.exec(line))
      .flatMap((m) => (m?.[1] && m[2] && m[3] ? [[m[1], Number(m[2]), m[3]] as const] : []));
    const inCode = Object.entries(WEATHER_PROBLEMS).map(([slug, p]) => [slug, p.status, p.title]);
    expect(rows.length).toBe(3);
    expect([...rows].sort()).toEqual(inCode.sort());
  });
});

describe('Weather (response)', () => {
  it('nhận ví dụ trong contract, đủ 14 ngày', () => {
    const parsed = Weather.parse(fullExample());
    expect(parsed.location.timezone).toBe('Asia/Ho_Chi_Minh');
    expect(parsed.holidaysAvailable).toBe(true);
    expect(parsed.days).toHaveLength(WEATHER_DAYS);
    expect(parsed.days[0]?.day).toBe('2026-12-31');
    expect(parsed.days[13]?.day).toBe('2027-01-13');
    expect(parsed.days[0]?.rainy).toBe(true);
    expect(parsed.days[0]?.holiday).toBeNull();
    expect(parsed.days[1]?.holiday).toEqual({ name: 'Tết Dương lịch', nameEn: "New Year's Day" });
  });

  it('từ chối response không đủ 14 ngày', () => {
    expect(Weather.safeParse(example()).success).toBe(false);
  });

  it('từ chối xác suất mưa 101 hay không nguyên', () => {
    expect(Weather.safeParse(withFirstDay({ rainProbabilityMax: 101 })).success).toBe(false);
    expect(Weather.safeParse(withFirstDay({ rainProbabilityMax: 59.5 })).success).toBe(false);
  });

  it('từ chối lượng mưa âm', () => {
    expect(Weather.safeParse(withFirstDay({ precipitationMm: -1 })).success).toBe(false);
  });

  it('từ chối ngày sai dạng YYYY-MM-DD', () => {
    expect(Weather.safeParse(withFirstDay({ day: '31/12/2026' })).success).toBe(false);
    expect(Weather.safeParse(withFirstDay({ day: '2026-12-31T00:00' })).success).toBe(false);
  });

  it('từ chối thiếu tempMaxC hay thiếu holiday (phải là null, không được vắng)', () => {
    expect(Weather.safeParse(withoutFirstDayKey('tempMaxC')).success).toBe(false);
    expect(Weather.safeParse(withoutFirstDayKey('holiday')).success).toBe(false);
  });

  it('nhận mã thời tiết lạ và nhiệt độ null', () => {
    const parsed = Weather.parse(
      withFirstDay({ weatherCode: 199, summary: 'Không rõ', tempMaxC: null, tempMinC: null }),
    );
    expect(parsed.days[0]?.weatherCode).toBe(199);
    expect(parsed.days[0]?.tempMaxC).toBeNull();
  });

  it('bỏ qua trường lạ', () => {
    expect(Weather.safeParse({ ...fullExample(), fetchedBy: 'api' }).success).toBe(true);
  });

  it('từ chối holiday thiếu nameEn', () => {
    expect(Weather.safeParse(withFirstDay({ holiday: { name: 'Lễ' } })).success).toBe(false);
  });
});
