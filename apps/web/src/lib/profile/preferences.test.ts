import { describe, expect, it } from 'vitest';
import { EMPTY_PREFERENCES, parsePreferences } from './preferences';

describe('parsePreferences', () => {
  it('chưa lưu, JSON hỏng hay không phải object thì trả về rỗng', () => {
    expect(parsePreferences(null)).toEqual(EMPTY_PREFERENCES);
    expect(parsePreferences('{oops')).toEqual(EMPTY_PREFERENCES);
    expect(parsePreferences('"cafe"')).toEqual(EMPTY_PREFERENCES);
    expect(parsePreferences('null')).toEqual(EMPTY_PREFERENCES);
  });

  it('đọc lại đủ các trường hợp lệ', () => {
    const saved = {
      placeTypes: ['museum', 'cafe'],
      setting: 'indoor',
      startArea: 'Bình Thạnh',
      startTime: 'morning',
      maxTravelMinutes: 30,
      transport: 'motorbike',
      companions: 'friends',
    };
    expect(parsePreferences(JSON.stringify(saved))).toEqual(saved);
  });

  it('bỏ mã lạ, gộp trùng và xếp loại địa điểm theo thứ tự cố định', () => {
    const parsed = parsePreferences(
      JSON.stringify({
        placeTypes: ['cafe', 'spa', 'museum', 'cafe', 42],
        setting: 'underwater',
        startArea: 'Hà Nội',
        startTime: 'noon',
        maxTravelMinutes: '30',
        transport: 'boat',
        companions: 'pets',
      }),
    );
    expect(parsed).toEqual({ ...EMPTY_PREFERENCES, placeTypes: ['museum', 'cafe'] });
  });
});
