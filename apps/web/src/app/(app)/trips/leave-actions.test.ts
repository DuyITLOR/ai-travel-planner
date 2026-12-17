import { beforeEach, describe, expect, it, vi } from 'vitest';

// Rời nhóm, mời ra, chuyển quyền, xoá nhóm (docs/contract/trips.md 4.8-4.10). Api client và
// Supabase giả như actions.test.ts: test không gọi mạng.
const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const AN = '0b7e1d2c-1111-4222-8333-944455556666';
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
  leaveTrip: vi.fn(),
  removeMember: vi.fn(),
  transferTrip: vi.fn(),
  deleteTrip: vi.fn(),
};
vi.mock('@/lib/trips/api', () => api);

const { ApiProblem } = await import('@/lib/api-server');
const actions = await import('./actions');

const empty = new FormData();

async function redirectOf(run: Promise<unknown>): Promise<string> {
  const err: unknown = await run.catch((e: unknown) => e);
  expect(err).toBeInstanceOf(Redirect);
  return err instanceof Redirect ? err.to : '';
}

beforeEach(() => {
  state.user = { id: ME };
  for (const f of Object.values(api)) f.mockReset();
  revalidatePath.mockClear();
});

describe('leaveTripAction', () => {
  it('rời nhóm bằng id của phiên, không lấy từ form, rồi về danh sách nhóm', async () => {
    api.leaveTrip.mockResolvedValue(undefined);
    const form = new FormData();
    form.append('userId', AN);
    expect(await redirectOf(actions.leaveTripAction(TRIP, {}, form))).toBe('/trips');
    expect(api.leaveTrip).toHaveBeenCalledWith(TRIP, ME);
    expect(revalidatePath).toHaveBeenCalledWith('/trips');
  });

  it('người tạo nhận câu hướng dẫn chuyển quyền, không chuyển trang', async () => {
    api.leaveTrip.mockRejectedValue(new ApiProblem(409, 'owner-cannot-leave'));
    const res = await actions.leaveTripAction(TRIP, {}, empty);
    expect(res.error).toMatch(/Chuyển quyền/);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('chưa đăng nhập: không gọi api', async () => {
    state.user = null;
    const res = await actions.leaveTripAction(TRIP, {}, empty);
    expect(res.error).toBeDefined();
    expect(api.leaveTrip).not.toHaveBeenCalled();
  });
});

describe('removeMemberAction và transferTripAction', () => {
  it('mời đúng người ra, báo thành công và làm mới trang nhóm', async () => {
    api.removeMember.mockResolvedValue({});
    const res = await actions.removeMemberAction(TRIP, AN, {}, empty);
    expect(api.removeMember).toHaveBeenCalledWith(TRIP, AN);
    expect(res.notice).toBeDefined();
    expect(revalidatePath).toHaveBeenCalledWith(`/trips/${TRIP}`);
  });

  it('người không còn trong nhóm và người không phải người tạo nhận câu tiếng Việt', async () => {
    api.removeMember.mockRejectedValue(new ApiProblem(404, 'member-not-found'));
    expect((await actions.removeMemberAction(TRIP, AN, {}, empty)).error).toMatch(
      /không còn trong nhóm/,
    );
    api.transferTrip.mockRejectedValue(new ApiProblem(403, 'not-trip-owner'));
    expect((await actions.transferTripAction(TRIP, AN, {}, empty)).error).toMatch(/người tạo/);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('chuyển quyền cho đúng người', async () => {
    api.transferTrip.mockResolvedValue({});
    const res = await actions.transferTripAction(TRIP, AN, {}, empty);
    expect(api.transferTrip).toHaveBeenCalledWith(TRIP, AN);
    expect(res.notice).toBeDefined();
  });
});

describe('deleteTripAction', () => {
  it('xoá rồi về danh sách nhóm', async () => {
    api.deleteTrip.mockResolvedValue(undefined);
    expect(await redirectOf(actions.deleteTripAction(TRIP, {}, empty))).toBe('/trips');
    expect(api.deleteTrip).toHaveBeenCalledWith(TRIP);
  });

  it('lỗi máy chủ không chuyển trang', async () => {
    api.deleteTrip.mockRejectedValue(new ApiProblem(500, 'internal'));
    const res = await actions.deleteTripAction(TRIP, {}, empty);
    expect(res.error).toBe('Có lỗi ở máy chủ. Thử lại sau.');
  });
});
