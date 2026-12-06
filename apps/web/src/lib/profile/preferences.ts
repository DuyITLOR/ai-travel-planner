// Điểm đến ưa thích và thói quen đi chơi. Hiện chỉ có ở web: lưu trong localStorage của trình duyệt,
// chưa có trong api (docs/contract/travel-profile.md chưa có các trường này), nên Agent chưa đọc được.
// Mã bám theo dữ liệu địa điểm (data/README.md) để sau này đưa lên api không phải đổi.

export const PLACE_TYPES = [
  'museum',
  'landmark',
  'religious_site',
  'park_nature',
  'entertainment',
  'art_culture',
  'shopping_mall',
  'market',
  'street_food',
  'restaurant',
  'cafe',
  'nightlife',
] as const;
export type PlaceType = (typeof PLACE_TYPES)[number];

export const PLACE_TYPE_LABEL: Record<PlaceType, string> = {
  museum: 'Bảo tàng',
  landmark: 'Địa danh & công trình',
  religious_site: 'Chùa, nhà thờ, đền',
  park_nature: 'Công viên & thiên nhiên',
  entertainment: 'Vui chơi giải trí',
  art_culture: 'Nghệ thuật, workshop & show',
  shopping_mall: 'Trung tâm thương mại',
  market: 'Chợ',
  street_food: 'Ăn vặt & quán bình dân',
  restaurant: 'Nhà hàng',
  cafe: 'Cà phê & trà',
  nightlife: 'Bar & về đêm',
};

export const SETTINGS = ['indoor', 'outdoor', 'no_preference'] as const;
export type Setting = (typeof SETTINGS)[number];

export const SETTING_LABEL: Record<Setting, { name: string; hint: string }> = {
  indoor: { name: 'Trong nhà', hint: 'Mát, không lo mưa' },
  outdoor: { name: 'Ngoài trời', hint: 'Công viên, phố đi bộ' },
  no_preference: { name: 'Sao cũng được', hint: 'Tuỳ thời tiết' },
};

/** Quận có trong dữ liệu địa điểm, tên quận cũ như `places.district`. */
export const START_AREAS = [
  'Quận 1',
  'Quận 3',
  'Quận 4',
  'Quận 5',
  'Quận 6',
  'Quận 7',
  'Quận 8',
  'Quận 10',
  'Quận 11',
  'Bình Thạnh',
  'Phú Nhuận',
  'Tân Bình',
  'Tân Phú',
  'Gò Vấp',
  'Bình Tân',
  'Thủ Đức',
  'Thủ Đức (Quận 2)',
  'Thủ Đức (Quận 9)',
  'Củ Chi',
  'Cần Giờ',
] as const;
export type StartArea = (typeof START_AREAS)[number];

export const START_TIMES = ['early', 'morning', 'afternoon', 'evening'] as const;
export type StartTime = (typeof START_TIMES)[number];

export const START_TIME_LABEL: Record<StartTime, { name: string; hint: string }> = {
  early: { name: 'Sáng sớm', hint: 'Trước 8h' },
  morning: { name: 'Buổi sáng', hint: '8h – 10h' },
  afternoon: { name: 'Buổi chiều', hint: 'Sau 12h' },
  evening: { name: 'Buổi tối', hint: 'Sau 17h' },
};

export const MAX_TRAVEL_MINUTES = [15, 30, 45] as const;
export type MaxTravelMinutes = (typeof MAX_TRAVEL_MINUTES)[number];

export const TRANSPORTS = ['motorbike', 'car', 'public_transport', 'walking'] as const;
export type Transport = (typeof TRANSPORTS)[number];

export const TRANSPORT_LABEL: Record<Transport, string> = {
  motorbike: 'Xe máy',
  car: 'Ô tô / Grab',
  public_transport: 'Xe buýt, metro',
  walking: 'Đi bộ',
};

export const COMPANIONS = ['solo', 'couple', 'friends', 'family'] as const;
export type Companion = (typeof COMPANIONS)[number];

export const COMPANION_LABEL: Record<Companion, string> = {
  solo: 'Một mình',
  couple: 'Hai người',
  friends: 'Nhóm bạn',
  family: 'Gia đình',
};

export type TravelPreferences = {
  placeTypes: PlaceType[];
  setting: Setting | null;
  startArea: StartArea | null;
  startTime: StartTime | null;
  maxTravelMinutes: MaxTravelMinutes | null;
  transport: Transport | null;
  companions: Companion | null;
};

export const EMPTY_PREFERENCES: TravelPreferences = {
  placeTypes: [],
  setting: null,
  startArea: null,
  startTime: null,
  maxTravelMinutes: null,
  transport: null,
  companions: null,
};

export const PREFERENCES_STORAGE_KEY = 'atp.travelPreferences.v1';

/** Mỗi tài khoản một khoá: máy dùng chung thì người sau không thấy (và không ghi đè) của người trước. */
function storageKey(userId: string): string {
  return `${PREFERENCES_STORAGE_KEY}:${userId}`;
}

function oneOf<T>(list: readonly T[], value: unknown): T | null {
  return list.includes(value as T) ? (value as T) : null;
}

/**
 * Đọc lại giá trị đã lưu. Dữ liệu hỏng, mã lạ hay kiểu sai thì bỏ đi, không làm vỡ form.
 * Danh sách luôn không trùng và theo thứ tự của hằng số ở trên.
 */
export function parsePreferences(raw: string | null): TravelPreferences {
  if (!raw) return EMPTY_PREFERENCES;
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return EMPTY_PREFERENCES;
  }
  if (typeof data !== 'object' || data === null) return EMPTY_PREFERENCES;
  const obj = data as Record<string, unknown>;
  const types = Array.isArray(obj.placeTypes) ? obj.placeTypes : [];
  return {
    placeTypes: PLACE_TYPES.filter((code) => types.includes(code)),
    setting: oneOf(SETTINGS, obj.setting),
    startArea: oneOf(START_AREAS, obj.startArea),
    startTime: oneOf(START_TIMES, obj.startTime),
    maxTravelMinutes: oneOf(MAX_TRAVEL_MINUTES, obj.maxTravelMinutes),
    transport: oneOf(TRANSPORTS, obj.transport),
    companions: oneOf(COMPANIONS, obj.companions),
  };
}

export function loadPreferences(userId: string): TravelPreferences {
  try {
    // Bản đầu lưu chung một khoá cho mọi tài khoản: xoá đi để không lộ sang người khác.
    window.localStorage.removeItem(PREFERENCES_STORAGE_KEY);
    return parsePreferences(window.localStorage.getItem(storageKey(userId)));
  } catch {
    // localStorage bị chặn (chế độ riêng tư, cookie bị tắt).
    return EMPTY_PREFERENCES;
  }
}

/** `false` khi trình duyệt không cho lưu. */
export function savePreferences(userId: string, prefs: TravelPreferences): boolean {
  try {
    window.localStorage.setItem(storageKey(userId), JSON.stringify(prefs));
    return true;
  } catch {
    return false;
  }
}
