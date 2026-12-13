import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { TripRequest } from './agent';
import {
  ITINERARY_PROBLEMS,
  ITINERARY_SOURCES,
  Itinerary,
  ItineraryCheck,
  ItinerarySummary,
} from './itinerary';

const contract = readFileSync(
  new URL('../../../docs/contract/itineraries.md', import.meta.url),
  'utf8',
);

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(heading: string): unknown {
  const from = contract.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(contract.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? 'null');
}

describe('bảng lỗi khớp mục 2 của contract', () => {
  it('mỗi dòng của bảng có trong ITINERARY_PROBLEMS, cùng status, title và thành viên thêm', () => {
    const rows = contract.split('\n').flatMap((line) => {
      const cells = line.split('|').map((c) => c.trim());
      const slug = /^`([a-z-]+)`$/.exec(cells[1] ?? '')?.[1];
      const status = Number(cells[2]);
      if (!slug || !Number.isInteger(status)) return [];
      const extra = /^`([a-zA-Z]+)`/.exec(cells[5] ?? '')?.[1];
      return [[slug, { status, title: cells[3] ?? '', ...(extra ? { extra } : {}) }] as const];
    });
    expect(Object.fromEntries(rows)).toEqual(ITINERARY_PROBLEMS);
  });
});

describe('Itinerary (response)', () => {
  it('nhận ví dụ trong contract', () => {
    const parsed = Itinerary.parse(exampleAfter('### 3.1 Itinerary'));
    expect(parsed.stops[0]?.note).toBe('Mua vé ở cổng Nam Kỳ Khởi Nghĩa');
    expect(parsed.cost.totalVnd).toBe(130000);
    expect(ITINERARY_SOURCES).toContain(parsed.source);
  });

  it('giữ trường lạ và nhận mã source lạ (mục 5)', () => {
    const example = exampleAfter('### 3.1 Itinerary') as Record<string, unknown>;
    const parsed = Itinerary.parse({ ...example, source: 'imported', sharedWith: [] });
    expect(parsed.source).toBe('imported');
    expect(parsed).toHaveProperty('sharedWith');
  });

  it('từ chối tiền không phải số nguyên và note thiếu', () => {
    const example = exampleAfter('### 3.1 Itinerary') as {
      cost: Record<string, unknown>;
      stops: Record<string, unknown>[];
    };
    expect(
      Itinerary.safeParse({ ...example, cost: { ...example.cost, totalVnd: 1.5 } }).success,
    ).toBe(false);
    const withoutNote = example.stops.map(({ note: _note, ...rest }) => rest);
    expect(Itinerary.safeParse({ ...example, stops: withoutNote }).success).toBe(false);
  });
});

describe('ItineraryCheck và ItinerarySummary', () => {
  it('nhận ví dụ trong contract', () => {
    expect(ItineraryCheck.parse(exampleAfter('### 3.3 ItineraryCheck')).complete).toBe(true);
    expect(ItinerarySummary.parse(exampleAfter('### 3.4 ItinerarySummary')).stopCount).toBe(4);
  });

  it('từ chối giờ sai dạng', () => {
    const example = exampleAfter('### 3.4 ItinerarySummary') as Record<string, unknown>;
    expect(ItinerarySummary.safeParse({ ...example, start: '8:00' }).success).toBe(false);
  });
});

describe('cảnh báo không chặn lưu (mục 3.1 warnings, 3.2 "Luật mưa")', () => {
  const unchecked = {
    rule: 'rain-unchecked',
    message: 'Chưa có dự báo thời tiết cho ngày 2026-12-13: chưa kiểm tra mưa ở Quán Hai.',
    placeId: 'p002',
  };

  it('ví dụ của contract có warnings rỗng ở lịch và ở mỗi ngày', () => {
    const parsed = Itinerary.parse(exampleAfter('### 3.1 Itinerary'));
    expect(parsed.warnings).toEqual([]);
    expect(parsed.days[0]?.warnings).toEqual([]);
    const check = ItineraryCheck.parse(exampleAfter('### 3.3 ItineraryCheck'));
    expect(check.warnings).toEqual([]);
    expect(check.days[0]?.warnings).toEqual([]);
  });

  it('nhận rain-unchecked kèm day, lịch vẫn complete', () => {
    const example = exampleAfter('### 3.1 Itinerary') as Record<string, unknown>;
    const parsed = Itinerary.parse({ ...example, warnings: [{ ...unchecked, day: '2026-12-13' }] });
    expect(parsed.complete).toBe(true);
    expect(parsed.warnings[0]).toMatchObject({ rule: 'rain-unchecked', day: '2026-12-13' });
    expect(
      Itinerary.safeParse({ ...example, warnings: [{ ...unchecked, day: '13/12' }] }).success,
    ).toBe(false);
    expect(Itinerary.safeParse({ ...example, warnings: ['mưa'] }).success).toBe(false);
  });

  it('dữ liệu cũ không có warnings đọc là []', () => {
    const example = exampleAfter('### 3.1 Itinerary') as {
      days: Record<string, unknown>[];
    } & Record<string, unknown>;
    const older = Object.fromEntries(Object.entries(example).filter(([k]) => k !== 'warnings'));
    const days = example.days.map((d) =>
      Object.fromEntries(Object.entries(d).filter(([k]) => k !== 'warnings')),
    );
    expect(Object.keys(older)).not.toContain('warnings');
    const parsed = Itinerary.parse({ ...older, days });
    expect(parsed.warnings).toEqual([]);
    expect(parsed.days[0]?.warnings).toEqual([]);
    const check = exampleAfter('### 3.3 ItineraryCheck') as Record<string, unknown>;
    const olderCheck = Object.fromEntries(Object.entries(check).filter(([k]) => k !== 'warnings'));
    expect(ItineraryCheck.parse(olderCheck).warnings).toEqual([]);
  });
});

describe('lưu vào nhóm (mục 3.2)', () => {
  it('ví dụ của contract có tripId null, mine true', () => {
    const parsed = Itinerary.parse(exampleAfter('### 3.1 Itinerary'));
    expect(parsed.tripId).toBeNull();
    expect(parsed.mine).toBe(true);
    expect(ItinerarySummary.parse(exampleAfter('### 3.4 ItinerarySummary')).tripId).toBeNull();
  });

  it('nhận tripId là UUID, từ chối chuỗi khác và mine thiếu', () => {
    const example = exampleAfter('### 3.1 Itinerary') as Record<string, unknown>;
    const tripId = '70000000-0000-4000-8000-000000000001';
    expect(Itinerary.parse({ ...example, tripId, mine: false }).tripId).toBe(tripId);
    expect(Itinerary.safeParse({ ...example, tripId: 'nhom-1' }).success).toBe(false);
    const withoutMine = Object.fromEntries(Object.entries(example).filter(([k]) => k !== 'mine'));
    expect(Itinerary.safeParse(withoutMine).success).toBe(false);
    const summary = exampleAfter('### 3.4 ItinerarySummary') as Record<string, unknown>;
    expect(ItinerarySummary.parse({ ...summary, tripId }).tripId).toBe(tripId);
  });
});

describe('tiền của nhóm (agent.md mục 3)', () => {
  const request = {
    day: '2026-12-12',
    start: '08:00',
    end: '21:00',
    people: 4,
    budgetPerPersonVnd: 500000,
    interests: [],
  };

  it('TripRequest nhận tổng của nhóm và mức trần, và vẫn nhận khi vắng cả hai', () => {
    expect(TripRequest.safeParse(request).success).toBe(true);
    const group = { ...request, groupBudgetVnd: 1_600_000, memberCapsVnd: [300_000, 450_000] };
    expect(TripRequest.parse(group).memberCapsVnd).toEqual([300_000, 450_000]);
  });

  it('TripRequest từ chối tiền nhóm không phải số nguyên không âm', () => {
    expect(TripRequest.safeParse({ ...request, groupBudgetVnd: 1.5 }).success).toBe(false);
    expect(TripRequest.safeParse({ ...request, memberCapsVnd: [-1] }).success).toBe(false);
  });

  it('cost của ItineraryCheck nhận groupBudgetVnd', () => {
    const check = exampleAfter('### 3.3 ItineraryCheck') as { cost: Record<string, unknown> };
    const parsed = ItineraryCheck.parse({
      ...check,
      cost: { ...check.cost, groupBudgetVnd: 1_600_000 },
    });
    expect(parsed.cost.groupBudgetVnd).toBe(1_600_000);
  });
});
