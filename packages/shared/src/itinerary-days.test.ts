import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  ITINERARY_DAYS_MAX,
  Itinerary,
  ItineraryCheck,
  ItinerarySummary,
  ItineraryViolation,
  WizardResume,
} from './itinerary';

// Chuyến nhiều ngày (docs/contract/itineraries.md mục 3.1–3.4, thay đổi 10 Dec 2026).

const contract = readFileSync(
  new URL('../../../docs/contract/itineraries.md', import.meta.url),
  'utf8',
);

function exampleAfter(heading: string): Record<string, unknown> {
  const from = contract.indexOf(heading);
  const block = /```json\n([\s\S]*?)\n```/.exec(contract.slice(from))?.[1];
  return JSON.parse(block ?? 'null');
}

describe('ví dụ của contract có các trường của chuyến nhiều ngày', () => {
  it('Itinerary: dayCount và days với một ngày', () => {
    const parsed = Itinerary.parse(exampleAfter('### 3.1 Itinerary'));
    expect(parsed.dayCount).toBe(1);
    expect(parsed.days[0]?.day).toBe(parsed.request.day);
    expect(parsed.days[0]?.stops).toEqual(parsed.stops);
  });

  it('ItineraryCheck và ItinerarySummary', () => {
    expect(ItineraryCheck.parse(exampleAfter('### 3.3 ItineraryCheck')).dayCount).toBe(1);
    expect(ItinerarySummary.parse(exampleAfter('### 3.4 ItinerarySummary')).dayCount).toBe(1);
  });

  it('giới hạn 7 ngày như DAYS_MAX của api', () => {
    expect(contract).toContain('mảng 1 tới 7 phần tử');
    expect(ITINERARY_DAYS_MAX).toBe(7);
    const summary = exampleAfter('### 3.4 ItinerarySummary');
    expect(ItinerarySummary.safeParse({ ...summary, dayCount: 8 }).success).toBe(false);
    expect(ItinerarySummary.safeParse({ ...summary, dayCount: 0 }).success).toBe(false);
  });
});

describe('ItineraryViolation', () => {
  it('nhận `day` khi có và khi không', () => {
    const v = { rule: 'over-budget', message: 'Vượt.', amountVnd: 2, limitVnd: 1 };
    expect(ItineraryViolation.parse(v)).toMatchObject(v);
    expect(ItineraryViolation.parse({ ...v, day: '2026-12-13' }).day).toBe('2026-12-13');
    expect(ItineraryViolation.safeParse({ ...v, day: '13/12' }).success).toBe(false);
  });
});

describe('WizardResume', () => {
  it('thiếu số ngày vẫn đọc được; số ngày ngoài 1–7 bị bỏ', () => {
    const values = {
      day: '2026-12-12',
      start: '08:00',
      end: '21:00',
      origin: '',
      who: 'solo',
      groupSize: 2,
      budgetTotalVnd: 1,
      lowestCapVnd: 0,
      interests: [],
      mode: 'agent',
    };
    const resume = {
      values,
      offer: {
        conversationId: 'c',
        text: '',
        request: {
          day: '2026-12-12',
          start: '08:00',
          end: '21:00',
          people: 1,
          budgetPerPersonVnd: 1,
          interests: [],
        },
        candidates: [],
        warnings: [],
      },
      choices: {},
    };
    expect(WizardResume.parse(resume).values.days).toBeUndefined();
    expect(WizardResume.safeParse({ ...resume, values: { ...values, days: 8 } }).success).toBe(
      false,
    );
  });
});
