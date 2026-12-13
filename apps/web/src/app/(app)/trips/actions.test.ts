import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với api client và Supabase giả: test không gọi mạng (quy tắc của repo).
const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const TRIP = '7a3e9c10-55b2-4d7e-9f00-3c2b1a0d9e8f';
const state = { user: { id: ME } as { id: string } | null };

vi.mock('@/lib/supabase/server', () => ({
  currentUser: async () => state.user,
  supabaseServer: async () => ({ auth: { getSession: async () => ({ data: { session: null } }) } }),
}));
const revalidatePath = vi.fn();
vi.mock('next/cache', () => ({ revalidatePath: (p: string) => revalidatePath(p) }));
class Redirect extends Error {
  constructor(readonly to: string) {
    super(`redirect ${to}`);
  }
}
vi.mock('next/navigation', () => ({
  redirect: (to: string) => {
    throw new Redirect(to);
  },
}));

const api = {
  createTrip: vi.fn(),
  updateTrip: vi.fn(),
  setMyCap: vi.fn(),
  newInvite: vi.fn(),
  joinTrip: vi.fn(),
};
vi.mock('@/lib/trips/api', () => api);

const { ApiProblem } = await import('@/lib/api-server');
const actions = await import('./actions');

function form(fields: Record<string, string>) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) f.append(k, v);
  return f;
}

function trip(over: Record<string, unknown> = {}) {
  return {
    id: TRIP,
    name: 'Cuối tuần',
    ownerId: ME,
    budgetVnd: 4000000,
    lowestCapVnd: null,
    members: [{ userId: ME, displayName: 'Linh', capVnd: null, isOwner: true, isMe: true }],
    invite: null,
    createdAt: '2026-12-09T03:00:00.000Z',
    ...over,
  };
}

beforeEach(() => {
  state.user = { id: ME };
  for (const f of Object.values(api)) f.mockReset();
  revalidatePath.mockClear();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('createTripAction', () => {
  it('gửi tên đã bỏ khoảng trắng và ngân sách số nguyên, rồi chuyển tới trang nhóm', async () => {
    api.createTrip.mockResolvedValue(trip());
    await expect(
      actions.createTripAction({}, form({ name: '  Cuối tuần ', budgetVnd: '4000000' })),
    ).rejects.toThrow(`redirect /trips/${TRIP}`);
    expect(api.createTrip).toHaveBeenCalledWith({ name: 'Cuối tuần', budgetVnd: 4000000 });
  });

  it('lỗi từng trường bằng tiếng Việt, không gọi api, giữ giá trị đã gõ', async () => {
    const r = await actions.createTripAction({}, form({ name: ' ', budgetVnd: '1.5' }));
    expect(r.fieldErrors?.name).toBeTruthy();
    expect(r.fieldErrors?.budgetVnd).toBeTruthy();
    expect(r.values).toEqual({ name: ' ', budgetVnd: '1.5' });
    expect(api.createTrip).not.toHaveBeenCalled();
  });

  it('chưa đăng nhập: không gọi api', async () => {
    state.user = null;
    const r = await actions.createTripAction({}, form({ name: 'Đi', budgetVnd: '1' }));
    expect(r.error).toMatch(/Đăng nhập/);
    expect(api.createTrip).not.toHaveBeenCalled();
  });
});

describe('setMyCapAction', () => {
  it('đặt cap cho chính người đang đăng nhập, không lấy id từ form', async () => {
    api.setMyCap.mockResolvedValue(
      trip({
        members: [{ userId: ME, displayName: 'Linh', capVnd: 800000, isOwner: true, isMe: true }],
      }),
    );
    const r = await actions.setMyCapAction(
      TRIP,
      {},
      form({ capVnd: '800000', userId: 'someone-else' }),
    );
    expect(api.setMyCap).toHaveBeenCalledWith(TRIP, ME, 800000);
    expect(r.notice).toMatch(/Đã lưu/);
    expect(r.values).toEqual({ capVnd: '800000' });
  });

  it('để trống là bỏ cap', async () => {
    api.setMyCap.mockResolvedValue(trip());
    const r = await actions.setMyCapAction(TRIP, {}, form({ capVnd: '' }));
    expect(api.setMyCap).toHaveBeenCalledWith(TRIP, ME, null);
    expect(r.notice).toMatch(/bỏ/);
  });

  it('403 not-own-cap thành câu tiếng Việt', async () => {
    api.setMyCap.mockRejectedValue(new ApiProblem(403, 'not-own-cap'));
    const r = await actions.setMyCapAction(TRIP, {}, form({ capVnd: '1' }));
    expect(r.error).toMatch(/của chính mình/);
  });
});

describe('updateTripAction và newInviteAction', () => {
  it('thành viên không phải người tạo nhận câu báo, không phải lỗi máy chủ', async () => {
    api.updateTrip.mockRejectedValue(new ApiProblem(403, 'not-trip-owner'));
    const r = await actions.updateTripAction(TRIP, {}, form({ name: 'Đi', budgetVnd: '5' }));
    expect(r.error).toMatch(/người tạo/);
    api.newInvite.mockRejectedValue(new ApiProblem(403, 'not-trip-owner'));
    expect((await actions.newInviteAction(TRIP, {}, form({}))).error).toMatch(/người tạo/);
  });

  it('người tạo đổi tổng ngân sách', async () => {
    api.updateTrip.mockResolvedValue(trip({ budgetVnd: 5000000 }));
    const r = await actions.updateTripAction(
      TRIP,
      {},
      form({ name: 'Cuối tuần', budgetVnd: '5000000' }),
    );
    expect(api.updateTrip).toHaveBeenCalledWith(TRIP, { name: 'Cuối tuần', budgetVnd: 5000000 });
    expect(r.values?.budgetVnd).toBe('5000000');
    expect(revalidatePath).toHaveBeenCalledWith(`/trips/${TRIP}`);
  });
});

describe('joinTripAction', () => {
  it('vào nhóm rồi chuyển tới trang nhóm', async () => {
    api.joinTrip.mockResolvedValue(trip());
    await expect(actions.joinTripAction('tok', {}, form({}))).rejects.toThrow(
      `redirect /trips/${TRIP}`,
    );
    expect(api.joinTrip).toHaveBeenCalledWith('tok');
  });

  it.each([
    ['invite-expired', 410, /hết hạn/],
    ['invite-not-found', 404, /không đúng/],
    ['trip-full', 409, /đủ 8/],
  ])('%s thành câu tiếng Việt', async (slug, status, message) => {
    api.joinTrip.mockRejectedValue(new ApiProblem(status, slug));
    expect((await actions.joinTripAction('tok', {}, form({}))).error).toMatch(message);
  });

  it('slug lạ 4xx hiện detail của api, 5xx thì câu chung', async () => {
    api.joinTrip.mockRejectedValue(new ApiProblem(422, 'new-thing', [], 'Một lý do mới.'));
    expect((await actions.joinTripAction('tok', {}, form({}))).error).toBe('Một lý do mới.');
    api.joinTrip.mockRejectedValue(new ApiProblem(500, 'internal'));
    expect((await actions.joinTripAction('tok', {}, form({}))).error).toMatch(/máy chủ/);
  });
});
