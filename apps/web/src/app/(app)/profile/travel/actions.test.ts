import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với api client và Supabase giả: test không gọi mạng (quy tắc của repo).
const state = { user: { id: '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22' } as { id: string } | null };

vi.mock('@/lib/supabase/server', () => ({
  currentUser: async () => state.user,
  supabaseServer: async () => ({ auth: { getSession: async () => ({ data: { session: null } }) } }),
}));
const revalidatePath = vi.fn();
vi.mock('next/cache', () => ({ revalidatePath: (p: string) => revalidatePath(p) }));

const putTravelProfile = vi.fn();
vi.mock('@/lib/profile/api', () => ({
  putTravelProfile: (input: unknown) => putTravelProfile(input),
}));

const { ApiProblem } = await import('@/lib/api-server');
const { saveTravelProfile } = await import('./actions');

const EMPTY = { interests: [], pace: null, dailyBudget: null, freeTimes: [] };
const PREV = { values: EMPTY };

function form(fields: [string, string][]) {
  const f = new FormData();
  for (const [k, v] of fields) f.append(k, v);
  return f;
}

const CHOSEN = form([
  ['interests', 'culture'],
  ['interests', 'cafe'],
  ['pace', 'moderate'],
  ['dailyBudget', '300k_500k'],
  ['freeTimes', 'saturday'],
]);
const CHOSEN_VALUES = {
  interests: ['culture', 'cafe'],
  pace: 'moderate',
  dailyBudget: '300k_500k',
  freeTimes: ['saturday'],
};

beforeEach(() => {
  state.user = { id: '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22' };
  putTravelProfile.mockReset();
  revalidatePath.mockClear();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('saveTravelProfile', () => {
  it('chưa đăng nhập: không gọi api, giữ lựa chọn trên form', async () => {
    state.user = null;
    const r = await saveTravelProfile(PREV, CHOSEN);
    expect(r.error).toMatch(/Đăng nhập/);
    expect(r.values).toEqual(CHOSEN_VALUES);
    expect(putTravelProfile).not.toHaveBeenCalled();
  });

  it('gửi đủ bốn trường và trả về bản api đã lưu', async () => {
    putTravelProfile.mockResolvedValue({
      // api xếp lại theo thứ tự của contract.
      interests: ['culture', 'cafe'],
      pace: 'moderate',
      dailyBudget: '300k_500k',
      freeTimes: ['saturday'],
      updatedAt: '2026-12-02T03:15:20.123Z',
    });
    const r = await saveTravelProfile(PREV, CHOSEN);
    expect(putTravelProfile).toHaveBeenCalledWith(CHOSEN_VALUES);
    expect(r.error).toBeUndefined();
    expect(r.savedAt).toEqual(expect.any(Number));
    expect(r.values).toEqual(CHOSEN_VALUES);
    expect(revalidatePath).toHaveBeenCalledWith('/profile/travel');
  });

  it('không chọn gì, hoặc chọn "Chưa chọn": gửi mảng rỗng và null', async () => {
    putTravelProfile.mockResolvedValue({ ...EMPTY, updatedAt: '2026-12-02T03:15:20.123Z' });
    await saveTravelProfile(PREV, form([]));
    await saveTravelProfile(
      PREV,
      form([
        ['pace', ''],
        ['dailyBudget', ''],
      ]),
    );
    expect(putTravelProfile.mock.calls).toEqual([[EMPTY], [EMPTY]]);
  });

  it('mã lạ trong form: báo lỗi tiếng Việt, không gọi api', async () => {
    const r = await saveTravelProfile(
      PREV,
      form([
        ['interests', 'cafe'],
        ['interests', "cafe' or 1=1"],
        ['pace', 'moderate'],
      ]),
    );
    expect(r.error).toBe('Sở thích không hợp lệ.');
    expect(r.savedAt).toBeUndefined();
    expect(putTravelProfile).not.toHaveBeenCalled();

    const budget = await saveTravelProfile(PREV, form([['dailyBudget', '300000']]));
    expect(budget.error).toBe('Mức chi không hợp lệ.');
  });

  it('trường là file thay vì chuỗi bị bỏ qua, không làm action lỗi', async () => {
    putTravelProfile.mockResolvedValue({ ...EMPTY, updatedAt: '2026-12-02T03:15:20.123Z' });
    const f = new FormData();
    f.append('interests', new Blob(['x']), 'x.txt');
    f.append('pace', new Blob(['x']), 'x.txt');
    const r = await saveTravelProfile(PREV, f);
    expect(r.error).toBeUndefined();
    expect(putTravelProfile).toHaveBeenCalledWith(EMPTY);
  });

  it.each([
    ['unauthenticated', 401, /Phiên đăng nhập đã hết/],
    ['validation', 400, /Lựa chọn không hợp lệ/],
    ['profile-not-found', 404, /chưa có hồ sơ người dùng/],
    ['database-unavailable', 503, /Không lưu được hồ sơ/],
    ['a-type-from-a-later-contract', 500, /Không lưu được hồ sơ/],
  ])('api trả %s: câu báo theo slug, giữ lựa chọn', async (slug, status, message) => {
    putTravelProfile.mockRejectedValue(new ApiProblem(status, slug));
    const r = await saveTravelProfile(PREV, CHOSEN);
    expect(r.error).toMatch(message);
    expect(r.savedAt).toBeUndefined();
    expect(r.values).toEqual(CHOSEN_VALUES);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('api không tới được: báo lỗi chung, không lộ nội dung lỗi', async () => {
    putTravelProfile.mockRejectedValue(new TypeError('fetch failed: ECONNREFUSED 127.0.0.1:4000'));
    const r = await saveTravelProfile(PREV, CHOSEN);
    expect(r.error).toBe('Không lưu được hồ sơ. Thử lại sau.');
    expect(r.values).toEqual(CHOSEN_VALUES);
  });
});
