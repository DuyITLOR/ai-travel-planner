import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  CapInput,
  JoinTripInput,
  NewTripInput,
  TRIP_MAX_MEMBERS,
  TRIP_NAME_MAX,
  Trip,
  TripList,
  inviteLink,
} from './trips';

const contract = readFileSync(new URL('../../../docs/contract/trips.md', import.meta.url), 'utf8');

function example(): unknown {
  const json = /```json\n([\s\S]*?)\n```/.exec(contract)?.[1];
  expect(json).toBeDefined();
  return JSON.parse(json ?? '');
}

describe('Trip (response)', () => {
  it('nhận ví dụ trong contract', () => {
    const trip = Trip.parse(example());
    expect(trip.budgetVnd).toBe(4000000);
    expect(trip.lowestCapVnd).toBe(800000);
    expect(trip.members.map((m) => m.capVnd)).toEqual([null, 800000]);
    expect(trip.invite?.token).toHaveLength(43);
  });

  it('nhận trip có link đã hết hạn (invite null) và giữ trường lạ', () => {
    const trip = Trip.parse({
      ...(example() as object),
      invite: null,
      lowestCapVnd: null,
      plans: [],
    });
    expect(trip.invite).toBeNull();
    expect(trip).toHaveProperty('plans', []);
  });

  it('từ chối tiền không phải số nguyên an toàn', () => {
    const base = example() as Record<string, unknown>;
    for (const budgetVnd of [1.5, -1, 2 ** 53, '4000000']) {
      expect(Trip.safeParse({ ...base, budgetVnd }).success).toBe(false);
    }
  });

  it('danh sách là { trips: [...] }', () => {
    expect(TripList.parse({ trips: [example()] }).trips).toHaveLength(1);
    expect(TripList.safeParse([example()]).success).toBe(false);
  });
});

describe('giới hạn khớp contract', () => {
  it('tên 1–80 ký tự, tối đa 8 thành viên', () => {
    expect(contract).toContain(`1–${TRIP_NAME_MAX} ký tự`);
    expect(contract).toContain(`đã có ${TRIP_MAX_MEMBERS} thành viên`);
  });
});

describe('NewTripInput (form tạo trip)', () => {
  it('bỏ khoảng trắng hai đầu và đổi ngân sách ra số nguyên', () => {
    expect(NewTripInput.parse({ name: '  Đà Lạt ', budgetVnd: '4000000' })).toEqual({
      name: 'Đà Lạt',
      budgetVnd: 4000000,
    });
  });

  it('nhận số có dấu chấm phân cách hàng nghìn, như ô nhập hiện ra', () => {
    for (const budgetVnd of ['20.000.000', '1.000', '999', '0']) {
      expect(NewTripInput.parse({ name: 'Đi', budgetVnd }).budgetVnd).toBe(
        Number(budgetVnd.replaceAll('.', '')),
      );
    }
  });

  it('báo lỗi tiếng Việt cho tên rỗng, tên quá dài và ngân sách sai', () => {
    for (const [input, path] of [
      [{ name: '   ', budgetVnd: '1' }, 'name'],
      [{ name: 'x'.repeat(81), budgetVnd: '1' }, 'name'],
      [{ name: 'Đi', budgetVnd: '-1' }, 'budgetVnd'],
      // Dấu chấm chỉ là phân cách hàng nghìn: nhóm nào cũng đúng 3 chữ số.
      [{ name: 'Đi', budgetVnd: '1.5' }, 'budgetVnd'],
      [{ name: 'Đi', budgetVnd: '20.00.000' }, 'budgetVnd'],
      [{ name: 'Đi', budgetVnd: '.000' }, 'budgetVnd'],
      [{ name: 'Đi', budgetVnd: '1,5' }, 'budgetVnd'],
      [{ name: 'Đi', budgetVnd: '' }, 'budgetVnd'],
    ] as const) {
      const r = NewTripInput.safeParse(input);
      expect(r.success).toBe(false);
      expect(r.error?.issues[0]?.path).toEqual([path]);
      expect(r.error?.issues[0]?.message).toMatch(/[ăâđêôơưàáạảãèéẹẻẽ]/i);
    }
  });
});

describe('CapInput (form cap của mình)', () => {
  it('để trống là bỏ cap, số là cap', () => {
    expect(CapInput.parse({ capVnd: '  ' })).toEqual({ capVnd: null });
    expect(CapInput.parse({ capVnd: '800000' })).toEqual({ capVnd: 800000 });
    expect(CapInput.parse({ capVnd: '800.000' })).toEqual({ capVnd: 800000 });
    expect(CapInput.safeParse({ capVnd: '-5' }).success).toBe(false);
    expect(CapInput.safeParse({ capVnd: '99999999999999999' }).success).toBe(false);
  });
});

describe('link mời', () => {
  it('ghép origin và token', () => {
    expect(inviteLink('https://atp.vercel.app/', 'abc_-1')).toBe(
      'https://atp.vercel.app/trips/join/abc_-1',
    );
  });

  it('JoinTripInput nhận token 1–100 ký tự', () => {
    expect(JoinTripInput.safeParse({ token: 'a'.repeat(43) }).success).toBe(true);
    expect(JoinTripInput.safeParse({ token: '' }).success).toBe(false);
    expect(JoinTripInput.safeParse({ token: 'a'.repeat(101) }).success).toBe(false);
  });
});

describe('ký tự lạ (contract 4.1, 4.7, thay đổi 2026-12-11)', () => {
  it('tên không nhận ký tự điều khiển, vẫn nhận chữ Việt và emoji', () => {
    for (const name of ['a\u0000b', 'a\nb', 'a\tb', 'a\u007fb', 'a\u009fb']) {
      const r = NewTripInput.safeParse({ name, budgetVnd: '1' });
      expect(r.success, JSON.stringify(name)).toBe(false);
      if (!r.success) expect(r.error.issues[0]?.path).toEqual(['name']);
    }
    expect(NewTripInput.safeParse({ name: 'Đi Sài Gòn 🌇', budgetVnd: '1' }).success).toBe(true);
  });

  it('token chỉ gồm chữ base64url', () => {
    for (const token of ['\u0000', 'a b', 'a+b', 'a/b', 'a=', 'é', 'a.b']) {
      expect(JoinTripInput.safeParse({ token }).success, JSON.stringify(token)).toBe(false);
    }
    expect(JoinTripInput.safeParse({ token: 'AZaz09-_' }).success).toBe(true);
  });
});
