import { describe, expect, it } from 'vitest';
import { type DraftStop, defaultTitle, toDayInputs } from './manual';
import { addDays, evenShare, requestMessage, validate } from './request';
import { loadResume, sameRequest } from './resume';

// Chuyến nhiều ngày (docs/contract/itineraries.md mục 3.2): ngày, phần tiền mỗi ngày, tin gửi
// Agent cho từng ngày, và bản nháp nhiều ngày của màn xếp thủ công.

describe('addDays', () => {
  it('đi qua cuối tháng và cuối năm', () => {
    expect(addDays('2026-12-12', 0)).toBe('2026-12-12');
    expect(addDays('2026-12-30', 3)).toBe('2027-01-02');
    expect(addDays('2027-02-27', 2)).toBe('2027-03-01');
  });

  it('trả nguyên chuỗi không phải một ngày', () => {
    expect(addDays('2026-02-31', 1)).toBe('2026-02-31');
    expect(addDays('mai', 1)).toBe('mai');
  });
});

describe('evenShare', () => {
  it('chia đều số còn lại, làm tròn xuống, không âm', () => {
    expect(evenShare(1_000_000, 3)).toBe(333_333);
    expect(evenShare(-5, 2)).toBe(0);
    expect(evenShare(100, 0)).toBe(0);
  });
});

const input = {
  day: '2026-12-13',
  start: '08:00',
  end: '21:00',
  origin: '',
  people: 2,
  budgetTotalVnd: 600_000,
  interests: ['Ăn uống'],
};

describe('requestMessage cho một ngày của chuyến', () => {
  it('nói đây là ngày mấy và các điểm không đề xuất lại', () => {
    const text = requestMessage({
      ...input,
      trip: { dayIndex: 1, dayCount: 3, avoid: ['Chợ Bến Thành', 'Dinh\nĐộc Lập'] },
    });
    expect(text).toContain('Đây là ngày 2/3 của một chuyến nhiều ngày.');
    expect(text).toContain('Các ngày trước đã đi: Chợ Bến Thành, Dinh Độc Lập.');
    expect(text.indexOf('Đây là ngày')).toBeLessThan(text.indexOf('Sở thích'));
  });

  it('chuyến một ngày giữ đúng tin cũ', () => {
    expect(requestMessage({ ...input, trip: { dayIndex: 0, dayCount: 1, avoid: ['x'] } })).toBe(
      requestMessage(input),
    );
  });

  it('danh sách dài bị cắt ở cuối, tin vẫn trong 2000 ký tự', () => {
    const avoid = Array.from({ length: 80 }, (_, i) => `Một địa điểm có tên khá dài số ${i}`);
    const text = requestMessage({ ...input, trip: { dayIndex: 6, dayCount: 7, avoid } });
    expect(text.length).toBeLessThanOrEqual(2000);
    expect(text.startsWith('Lập lịch đi chơi TP.HCM ngày 2026-12-13')).toBe(true);
  });
});

describe('validate', () => {
  it('số ngày từ 1 tới 7, tiền là của cả chuyến', () => {
    const base = { ...input, day: '2026-12-13' };
    expect(
      validate({ ...base, trip: { dayIndex: 0, dayCount: 8, avoid: [] } }, '2026-12-10').days,
    ).toBeDefined();
    const errors = validate(
      { ...base, budgetTotalVnd: 0, trip: { dayIndex: 0, dayCount: 3, avoid: [] } },
      '2026-12-10',
    );
    expect(errors.budget).toBe('Nhập số tiền cho cả chuyến.');
    expect(errors.days).toBeUndefined();
  });
});

const stop = (start: string, end: string): DraftStop => ({
  key: `${start}-${end}`,
  placeId: 'p001',
  start,
  end,
  items: [],
  note: '',
});

describe('toDayInputs', () => {
  it('giữ từng ngày, ngày trống vẫn là một ngày', () => {
    const days = toDayInputs([[stop('10:00', '11:00'), stop('08:00', '09:00')], []]);
    expect(days?.map((d) => d.map((s) => s.start))).toEqual([['08:00', '10:00'], []]);
  });

  it('một dòng gõ sai ở bất kỳ ngày nào thì chưa gửi được', () => {
    expect(toDayInputs([[stop('08:00', '09:00')], [stop('10:00', '09:00')]])).toBeNull();
  });
});

describe('defaultTitle', () => {
  it('nêu số ngày của chuyến', () => {
    expect(defaultTitle('2026-12-12', 3)).toBe('Chuyến 3 ngày từ Thứ Bảy 2026-12-12');
    expect(defaultTitle('2026-12-12')).toBe('Đi chơi Thứ Bảy 2026-12-12');
  });
});

describe('resume của chuyến nhiều ngày', () => {
  const values = {
    day: '2026-12-12',
    start: '08:00',
    end: '21:00',
    origin: '',
    who: 'solo' as const,
    groupSize: 2,
    budgetTotalVnd: 900_000,
    lowestCapVnd: 0,
    interests: ['food'],
    mode: 'agent' as const,
  };

  it('đổi số ngày là một yêu cầu khác; thiếu số ngày là 1', () => {
    expect(sameRequest({ ...values, days: 2 }, { ...values, days: 3 })).toBe(false);
    expect(sameRequest(values, { ...values, days: 1 })).toBe(true);
  });

  it('bản giữ từ trước khi có chuyến nhiều ngày vẫn đọc được, đúng như đã ghi', () => {
    const old = {
      values,
      offer: {
        conversationId: 'c1',
        text: '',
        request: {
          day: '2026-12-12',
          start: '08:00',
          end: '21:00',
          people: 1,
          budgetPerPersonVnd: 900_000,
          interests: [],
        },
        candidates: [],
        warnings: [],
      },
      choices: {},
    };
    const data = new Map([['atp:itinerary:resume:v1', JSON.stringify(old)]]);
    const storage: Storage = {
      length: data.size,
      clear: () => data.clear(),
      key: (i) => [...data.keys()][i] ?? null,
      getItem: (k) => data.get(k) ?? null,
      setItem: (k, v) => void data.set(k, v),
      removeItem: (k) => void data.delete(k),
    };
    const kept = loadResume(storage);
    expect(kept).toEqual(old);
  });
});
