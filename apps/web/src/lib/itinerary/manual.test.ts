import { describe, expect, it } from 'vitest';
import {
  type DraftStop,
  addStop,
  defaultTitle,
  draftFrom,
  findPlaces,
  itemError,
  nextSlot,
  quantityOf,
  requestErrors,
  setQuantity,
  sortStops,
  stopError,
  stopsWithoutItem,
  toMinutes,
  toStopInputs,
  toTime,
} from './manual';

const stop = (patch: Partial<DraftStop> = {}): DraftStop => ({
  key: 'k',
  placeId: 'p001',
  start: '09:00',
  end: '10:00',
  items: [],
  note: '',
  ...patch,
});

describe('giờ', () => {
  it('đổi HH:MM sang phút và ngược lại', () => {
    expect(toMinutes('08:30')).toBe(510);
    expect(toTime(510)).toBe('08:30');
    expect(toTime(5000)).toBe('23:59');
    expect(toTime(-5)).toBe('00:00');
  });

  it('từ chối giờ sai dạng', () => {
    for (const bad of ['', '8:30', '24:00', '12:60', '12:3', 'ab:cd', '12:30 ']) {
      expect(toMinutes(bad), bad).toBeNull();
    }
  });
});

describe('sortStops', () => {
  it('xếp theo giờ bắt đầu, dòng chưa có giờ nằm cuối và giữ thứ tự', () => {
    const sorted = sortStops([
      stop({ key: 'c', start: '', end: '' }),
      stop({ key: 'b', start: '13:00', end: '14:00' }),
      stop({ key: 'd', start: '', end: '' }),
      stop({ key: 'a', start: '09:00', end: '10:00' }),
    ]);
    expect(sorted.map((s) => s.key)).toEqual(['a', 'b', 'c', 'd']);
  });
});

describe('nextSlot và addStop', () => {
  it('điểm đầu tiên bắt đầu từ đầu chuyến, dài bằng thời lượng thường gặp', () => {
    expect(nextSlot([], '08:00', 90)).toEqual({ start: '08:00', end: '09:30' });
  });

  it('điểm sau cách điểm kết thúc muộn nhất 30 phút', () => {
    const stops = [stop({ end: '10:00' }), stop({ start: '07:00', end: '11:15' })];
    expect(nextSlot(stops, '08:00', 60)).toEqual({ start: '11:45', end: '12:45' });
  });

  it('không vượt quá 23:59 và luôn kết thúc sau khi bắt đầu', () => {
    const slot = nextSlot([stop({ start: '22:00', end: '23:50' })], '08:00', 120);
    expect(slot).toEqual({ start: '23:58', end: '23:59' });
  });

  it('thời lượng hỏng thì dùng 60 phút', () => {
    expect(nextSlot([], '08:00', Number.NaN)).toEqual({ start: '08:00', end: '09:00' });
    expect(nextSlot([], '08:00', 0)).toEqual({ start: '08:00', end: '09:00' });
  });

  it('thêm tối đa 12 điểm', () => {
    let stops: DraftStop[] = [];
    for (let i = 0; i < 15; i += 1) {
      stops = addStop(stops, { id: 'p001', typical_duration_min: 10 }, '06:00', `k${i}`);
    }
    expect(stops).toHaveLength(12);
    expect(stops[0]).toMatchObject({ placeId: 'p001', start: '06:00', end: '06:10', note: '' });
  });
});

describe('món', () => {
  it('đặt, đổi và bỏ số lượng', () => {
    let s = setQuantity(stop(), 'a', 2);
    s = setQuantity(s, 'b', 1);
    expect(quantityOf(s, 'a')).toBe(2);
    s = setQuantity(s, 'a', 0);
    expect(s.items).toEqual([{ itemId: 'b', quantity: 1 }]);
    expect(quantityOf(s, 'a')).toBe(0);
  });

  it('kẹp số lượng trong 0 tới 20 và bỏ phần lẻ', () => {
    expect(quantityOf(setQuantity(stop(), 'a', 99), 'a')).toBe(20);
    expect(quantityOf(setQuantity(stop(), 'a', 2.9), 'a')).toBe(2);
    expect(setQuantity(stop(), 'a', -3).items).toEqual([]);
    expect(setQuantity(stop(), 'a', Number.NaN).items).toEqual([]);
  });
});

describe('toStopInputs', () => {
  it('xếp theo giờ, cắt ghi chú, ghi chú rỗng thành null', () => {
    const inputs = toStopInputs([
      stop({ placeId: 'p002', start: '13:00', end: '14:00', note: '   ' }),
      stop({ note: '  Ngồi tầng 2  ', items: [{ itemId: 'a', quantity: 1 }] }),
    ]);
    expect(inputs).toEqual([
      {
        placeId: 'p001',
        start: '09:00',
        end: '10:00',
        items: [{ itemId: 'a', quantity: 1 }],
        note: 'Ngồi tầng 2',
      },
      { placeId: 'p002', start: '13:00', end: '14:00', items: [], note: null },
    ]);
  });

  it('còn dòng gõ sai thì không gửi', () => {
    expect(stopError(stop({ end: '09:00' }))).toBe('Giờ đi phải sau giờ đến.');
    expect(stopError(stop({ start: '' }))).toBe('Chọn giờ đến và giờ đi.');
    expect(toStopInputs([stop(), stop({ end: '08:00' })])).toBeNull();
  });

  it('ghi chú dài bị cắt còn 200 ký tự', () => {
    const inputs = toStopInputs([stop({ note: 'n'.repeat(300) })]);
    expect(inputs?.[0]?.note).toHaveLength(200);
  });
});

describe('món ở mỗi điểm (itineraries.md 3.2, luật no-item khi lưu)', () => {
  it('điểm chưa chọn món nào thì báo, chọn rồi thì thôi', () => {
    expect(itemError(stop())).toBe('Chọn ít nhất một món ở điểm này (vé vào cửa cũng là một món).');
    expect(itemError(stop({ items: [{ itemId: 'a', quantity: 0 }] }))).not.toBeNull();
    expect(itemError(stop({ items: [{ itemId: 'a', quantity: 1 }] }))).toBeNull();
  });

  it('đếm điểm chưa có món trên mọi ngày, để không cho bấm Lưu', () => {
    const fed = stop({ items: [{ itemId: 'a', quantity: 1 }] });
    expect(stopsWithoutItem([[fed], []])).toBe(0);
    expect(stopsWithoutItem([[fed, stop()], [stop({ key: 'k2' })]])).toBe(2);
  });

  it('điểm vừa thêm chưa có món, nên phải chọn trước khi lưu', () => {
    const added = addStop([], { id: 'p001', typical_duration_min: 60 }, '08:00', 'k');
    expect(stopsWithoutItem([added])).toBe(1);
  });
});

describe('draftFrom', () => {
  it('giữ id, giờ, món và ghi chú; mỗi dòng một key', () => {
    let n = 0;
    const draft = draftFrom(
      [
        {
          placeId: 'p001',
          start: '09:00',
          end: '10:00',
          items: [{ itemId: 'a', quantity: 2 }],
          note: null,
        },
        { placeId: 'p002', start: '11:00', end: '12:00', items: [], note: 'Gần chợ' },
      ],
      () => `k${(n += 1)}`,
    );
    expect(draft).toEqual([
      {
        key: 'k1',
        placeId: 'p001',
        start: '09:00',
        end: '10:00',
        items: [{ itemId: 'a', quantity: 2 }],
        note: '',
      },
      { key: 'k2', placeId: 'p002', start: '11:00', end: '12:00', items: [], note: 'Gần chợ' },
    ]);
  });
});

describe('requestErrors', () => {
  const request = {
    day: '2026-12-12',
    start: '08:00',
    end: '21:00',
    people: 2,
    budgetPerPersonVnd: 500000,
    interests: [],
  };

  it('yêu cầu đúng thì không có lỗi', () => {
    expect(requestErrors(request)).toEqual({});
  });

  it('báo từng trường sai', () => {
    expect(
      Object.keys(
        requestErrors({
          ...request,
          day: '2026-02-31',
          end: '07:00',
          people: 0,
          budgetPerPersonVnd: 1.5,
        }),
      ),
    ).toEqual(['day', 'end', 'people', 'budget']);
  });
});

describe('defaultTitle và findPlaces', () => {
  it('đặt tên theo thứ và ngày', () => {
    expect(defaultTitle('2026-12-12')).toBe('Đi chơi Thứ Bảy 2026-12-12');
    expect(defaultTitle('không phải ngày')).toBe('Lịch đi chơi');
  });

  it('tìm không dấu theo tên, quận và loại', () => {
    const places = [
      { name: 'Chợ Bến Thành', district: 'Quận 1', category: 'market' as const },
      { name: 'Cà phê Vợt', district: 'Phú Nhuận', category: 'cafe' as const },
    ];
    expect(findPlaces(places, 'ben thanh', '').map((p) => p.name)).toEqual(['Chợ Bến Thành']);
    expect(findPlaces(places, 'phu nhuan', '').map((p) => p.name)).toEqual(['Cà phê Vợt']);
    expect(findPlaces(places, '', 'cafe').map((p) => p.name)).toEqual(['Cà phê Vợt']);
    expect(findPlaces(places, 'ben thanh', 'cafe')).toEqual([]);
    expect(findPlaces(places, '', '')).toHaveLength(2);
  });
});
