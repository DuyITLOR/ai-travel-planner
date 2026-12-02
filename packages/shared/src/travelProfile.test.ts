import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  DAILY_BUDGETS,
  FREE_TIMES,
  INTERESTS,
  PACES,
  TravelProfile,
  TravelProfileInput,
} from './travelProfile';

const contract = readFileSync(
  new URL('../../../docs/contract/travel-profile.md', import.meta.url),
  'utf8',
);

/** Dòng của một trường trong bảng mục 3 của contract (bảng đầu tiên có trường đó). */
function fieldRow(name: string): string {
  return contract.split('\n').find((line) => line.startsWith(`| \`${name}\``)) ?? '';
}

/** Các mã viết trong dấu backtick của một dòng, bỏ tên trường, `null` và tên cột khác. */
function codesIn(row: string, skip: string[]): string[] {
  return [...row.matchAll(/`([a-z0-9_]+)`/g)].flatMap((m) => {
    const value = m[1];
    return value !== undefined && !skip.includes(value) ? [value] : [];
  });
}

describe('các mã khớp mục 3 của contract', () => {
  it('17 tag sở thích, đúng thứ tự', () => {
    expect(codesIn(fieldRow('interests'), ['interests'])).toEqual([...INTERESTS]);
  });

  it('nhịp đi', () => {
    expect(codesIn(fieldRow('pace'), ['pace', 'null'])).toEqual([...PACES]);
  });

  it('mức chi', () => {
    expect(codesIn(fieldRow('dailyBudget'), ['null'])).toEqual([...DAILY_BUDGETS]);
  });

  it('thời gian rảnh, đúng thứ tự', () => {
    expect(codesIn(fieldRow('freeTimes'), [])).toEqual([...FREE_TIMES]);
  });
});

describe('TravelProfile (response)', () => {
  it('nhận ví dụ trong contract', () => {
    const example = /```json\n([\s\S]*?)\n```/.exec(contract)?.[1];
    expect(example).toBeDefined();
    const parsed = TravelProfile.parse(JSON.parse(example ?? ''));
    expect(parsed.interests).toEqual(['culture', 'street_food', 'cafe']);
    expect(parsed.updatedAt).toBe('2026-12-02T03:15:20.123Z');
  });

  it('nhận hồ sơ chưa lưu lần nào', () => {
    const empty = { interests: [], pace: null, dailyBudget: null, freeTimes: [], updatedAt: null };
    expect(TravelProfile.parse(empty)).toEqual(empty);
  });

  it('giữ mã lạ và trường lạ mà bản sau của contract có thể thêm', () => {
    const parsed = TravelProfile.parse({
      interests: ['cafe', 'surfing'],
      pace: 'sprint',
      dailyBudget: null,
      freeTimes: ['monday'],
      updatedAt: null,
      companions: 'friends',
    });
    expect(parsed.interests).toEqual(['cafe', 'surfing']);
    expect(parsed).toHaveProperty('companions', 'friends');
  });

  it('từ chối response sai hình dạng', () => {
    expect(TravelProfile.safeParse({ interests: 'cafe' }).success).toBe(false);
    expect(
      TravelProfile.safeParse({ interests: [], pace: null, dailyBudget: null, freeTimes: [] })
        .success,
    ).toBe(false);
    expect(
      TravelProfile.safeParse({
        interests: [1],
        pace: null,
        dailyBudget: null,
        freeTimes: [],
        updatedAt: null,
      }).success,
    ).toBe(false);
  });
});

describe('TravelProfileInput (form)', () => {
  const valid = {
    interests: ['culture', 'cafe'],
    pace: 'moderate',
    dailyBudget: '300k_500k',
    freeTimes: ['saturday'],
  };

  it('nhận lựa chọn hợp lệ, kể cả để trống hết', () => {
    expect(TravelProfileInput.parse(valid)).toEqual(valid);
    const none = { interests: [], pace: null, dailyBudget: null, freeTimes: [] };
    expect(TravelProfileInput.parse(none)).toEqual(none);
  });

  it('từ chối mã lạ, báo bằng tiếng Việt', () => {
    const r = TravelProfileInput.safeParse({
      interests: ['cafe', "cafe' or 1=1"],
      pace: 'sprint',
      dailyBudget: '300000',
      freeTimes: ['monday'],
    });
    const fe = r.error?.flatten().fieldErrors;
    expect(fe?.interests?.[0]).toBe('Sở thích không hợp lệ.');
    expect(fe?.pace?.[0]).toBe('Nhịp đi không hợp lệ.');
    expect(fe?.dailyBudget?.[0]).toBe('Mức chi không hợp lệ.');
    expect(fe?.freeTimes?.[0]).toBe('Thời gian rảnh không hợp lệ.');
  });

  it('đủ bốn trường mới hợp lệ: PUT thay cả hồ sơ', () => {
    expect(TravelProfileInput.safeParse({ interests: ['cafe'] }).success).toBe(false);
    expect(TravelProfileInput.safeParse({ ...valid, pace: undefined }).success).toBe(false);
  });

  it('mức chi là mã khoảng, không nhận số tiền', () => {
    expect(TravelProfileInput.safeParse({ ...valid, dailyBudget: 300000 }).success).toBe(false);
  });
});
