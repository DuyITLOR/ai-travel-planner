import { afterEach, describe, expect, it } from 'vitest';
import { type Resume, loadResume, sameRequest, saveResume } from './resume';

/** A Storage in memory, or one that throws like a blocked or full one. */
function storage(throws = false): Storage {
  const data = new Map<string, string>();
  const guard = () => {
    if (throws) throw new Error('blocked');
  };
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    key: (i) => [...data.keys()][i] ?? null,
    getItem: (k) => (guard(), data.get(k) ?? null),
    setItem: (k, v) => (guard(), void data.set(k, v)),
    removeItem: (k) => (guard(), void data.delete(k)),
  };
}

const values: Resume['values'] = {
  day: '2026-12-12',
  start: '08:00',
  end: '21:00',
  origin: ' Quận 5 ',
  who: 'group',
  groupSize: 2,
  budgetTotalVnd: 1_200_000,
  lowestCapVnd: 0,
  interests: ['food', 'photography'],
  mode: 'agent',
};

const resume: Resume = {
  values,
  offer: {
    conversationId: 'c0de0000-0000-4000-8000-000000000001',
    text: 'Đây là các điểm hợp với bạn.',
    request: {
      day: '2026-12-12',
      start: '08:00',
      end: '21:00',
      people: 2,
      budgetPerPersonVnd: 600_000,
      interests: ['ăn uống'],
      groupBudgetVnd: 1_200_000,
    },
    candidates: [
      {
        placeId: 'p091',
        name: 'Bánh mì Huỳnh Hoa',
        category: 'street_food',
        district: 'Quận 1',
        indoorOutdoor: 'outdoor',
        ticketPriceVnd: null,
        score: 9,
        reason: 'Hợp với sở thích ăn uống.',
      },
    ],
    warnings: [],
  },
  choices: { p091: 'pinned' },
};

describe('loadResume / saveResume', () => {
  let s = storage();
  afterEach(() => {
    s = storage();
  });

  it('gives back what was kept, and nothing once cleared', () => {
    saveResume(s, resume);
    expect(loadResume(s)).toEqual(resume);
    saveResume(s, null);
    expect(loadResume(s)).toBeNull();
  });

  it('refuses what is not JSON or not the shape', () => {
    s.setItem('atp:itinerary:resume:v1', '{not json');
    expect(loadResume(s)).toBeNull();
    s.setItem('atp:itinerary:resume:v1', JSON.stringify({ ...resume, choices: { p091: 'kept' } }));
    expect(loadResume(s)).toBeNull();
    const badMoney = { ...resume, values: { ...values, budgetTotalVnd: 1.5 } };
    s.setItem('atp:itinerary:resume:v1', JSON.stringify(badMoney));
    expect(loadResume(s)).toBeNull();
  });

  it('never throws when storage is blocked or missing', () => {
    expect(() => saveResume(storage(true), resume)).not.toThrow();
    expect(loadResume(storage(true))).toBeNull();
    expect(loadResume(undefined)).toBeNull();
  });
});

describe('sameRequest', () => {
  it('ignores the order of interests, spaces around the origin and the mode', () => {
    expect(
      sameRequest(values, {
        ...values,
        origin: 'Quận 5',
        interests: ['photography', 'food'],
        mode: 'manual',
      }),
    ).toBe(true);
  });

  it('sees a change of day, hours, people, money or interests', () => {
    expect(sameRequest(values, { ...values, day: '2026-12-13' })).toBe(false);
    expect(sameRequest(values, { ...values, end: '20:00' })).toBe(false);
    expect(sameRequest(values, { ...values, groupSize: 3 })).toBe(false);
    expect(sameRequest(values, { ...values, budgetTotalVnd: 1_000_000 })).toBe(false);
    expect(sameRequest(values, { ...values, lowestCapVnd: 300_000 })).toBe(false);
    expect(sameRequest(values, { ...values, interests: ['food'] })).toBe(false);
  });

  it('treats a solo trip as one person whatever the group fields say', () => {
    const solo = { ...values, who: 'solo' as const };
    expect(sameRequest(solo, { ...solo, groupSize: 7, lowestCapVnd: 100_000 })).toBe(true);
  });
});
