import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với api client và phiên giả: test không gọi mạng.
const session = { user: { id: 'me' } as { id: string } | null };
vi.mock('@/lib/supabase/server', () => ({ currentUser: async () => session.user }));
vi.mock('@/lib/supabase/config', () => ({ isSupabaseConfigured: true }));
const revalidatePath = vi.fn();
vi.mock('next/cache', () => ({
  revalidatePath: (p: string, t?: string) => revalidatePath(p, t),
}));

class ApiProblem extends Error {
  constructor(
    readonly status: number,
    readonly slug: string,
    readonly pointers: string[] = [],
    readonly detail: string = '',
  ) {
    super(`api ${status} ${slug}`);
  }
}
const api = {
  reviewPostApi: vi.fn(),
  reviewApplicationApi: vi.fn(),
  reviewReportApi: vi.fn(),
  reviewPlaceReportApi: vi.fn(),
  setBusinessApi: vi.fn(),
  setCompanionVisibilityApi: vi.fn(),
};
vi.mock('@/lib/admin/api', () => ({ ApiProblem, ...api }));

const {
  reviewPost,
  reviewApplication,
  reviewPlaceReport,
  reviewReport,
  revokeBusiness,
  unhideFromCompanions,
} = await import('./actions');
const business = { applyBusinessApi: vi.fn() };
vi.mock('@/lib/business/api', () => ({ ApiProblem, ...business }));
const { applyBusiness } = await import('@/lib/business/actions');

const POST = '11111111-2222-4333-8444-555555555555';
const USER = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';

function form(fields: Record<string, string>) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) f.append(k, v);
  return f;
}

beforeEach(() => {
  session.user = { id: 'me' };
  for (const fn of [...Object.values(api), ...Object.values(business)]) fn.mockReset();
  revalidatePath.mockClear();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('reviewPost', () => {
  it('duyệt: gọi api, tải lại /admin', async () => {
    const r = await reviewPost({}, form({ postId: POST, decision: 'approve', note: '' }));
    expect(r).toMatchObject({ ok: true, notice: 'Đã duyệt bài.' });
    expect(api.reviewPostApi).toHaveBeenCalledWith(POST, { decision: 'approve', note: null });
    expect(revalidatePath).toHaveBeenCalledWith('/admin', 'layout');
  });

  it('từ chối thiếu lý do: báo lỗi, không gọi api', async () => {
    const r = await reviewPost({}, form({ postId: POST, decision: 'reject', note: '  ' }));
    expect(r.error).toBe('Nhập lý do từ chối.');
    expect(api.reviewPostApi).not.toHaveBeenCalled();
  });

  it('id không phải uuid hoặc chưa đăng nhập: không gọi api', async () => {
    expect((await reviewPost({}, form({ postId: '../x', decision: 'approve' }))).error).toBe(
      'Không tìm thấy bài này.',
    );
    session.user = null;
    expect((await reviewPost({}, form({ postId: POST, decision: 'approve' }))).error).toMatch(
      /Đăng nhập lại/,
    );
    expect(api.reviewPostApi).not.toHaveBeenCalled();
  });

  it('not-admin: câu rõ ràng, không tải lại', async () => {
    api.reviewPostApi.mockRejectedValue(new ApiProblem(403, 'not-admin'));
    const r = await reviewPost({}, form({ postId: POST, decision: 'approve' }));
    expect(r.error).toBe('Tài khoản của bạn không có quyền quản trị.');
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('already-reviewed: báo đã xử lý và tải lại danh sách', async () => {
    api.reviewPostApi.mockRejectedValue(new ApiProblem(409, 'already-reviewed'));
    const r = await reviewPost({}, form({ postId: POST, decision: 'reject', note: 'Sai giá' }));
    expect(r.error).toMatch(/đã được xử lý/);
    expect(r.ok).toBeUndefined();
    expect(revalidatePath).toHaveBeenCalledWith('/admin', 'layout');
  });

  it('validation ở /note từ api: câu về lý do; lỗi mạng: câu chung', async () => {
    api.reviewPostApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/note']));
    expect((await reviewPost({}, form({ postId: POST, decision: 'approve' }))).error).toMatch(
      /Lý do/,
    );
    api.reviewPostApi.mockRejectedValue(new TypeError('fetch failed'));
    expect((await reviewPost({}, form({ postId: POST, decision: 'approve' }))).error).toBe(
      'Không lưu được. Thử lại sau.',
    );
  });
});

describe('reviewApplication và revokeBusiness', () => {
  it('application-not-found và already-reviewed', async () => {
    api.reviewApplicationApi.mockRejectedValue(new ApiProblem(404, 'application-not-found'));
    const f = form({ applicationId: USER, decision: 'approve' });
    expect((await reviewApplication({}, f)).error).toBe('Không tìm thấy đơn này.');
    api.reviewApplicationApi.mockRejectedValue(new ApiProblem(409, 'already-reviewed'));
    expect((await reviewApplication({}, f)).error).toMatch(/đã được xử lý/);
  });

  it('thu hồi gửi false', async () => {
    const r = await revokeBusiness({}, form({ userId: USER }));
    expect(r.ok).toBe(true);
    expect(api.setBusinessApi).toHaveBeenCalledWith(USER, false);
  });
});

describe('reviewReport', () => {
  it('đã xử lý kèm ẩn khỏi gợi ý', async () => {
    await reviewReport(
      {},
      form({ reportId: USER, decision: 'resolve', hideProfile: 'on', note: ' Spam ' }),
    );
    expect(api.reviewReportApi).toHaveBeenCalledWith(USER, {
      decision: 'resolve',
      hideProfile: true,
      note: 'Spam',
    });
  });

  it('bỏ qua mà vẫn đánh dấu ẩn: báo lỗi, không gọi api', async () => {
    const r = await reviewReport(
      {},
      form({ reportId: USER, decision: 'dismiss', hideProfile: 'on' }),
    );
    expect(r.error).toMatch(/đã xử lý/);
    expect(api.reviewReportApi).not.toHaveBeenCalled();
  });

  it('report-not-found', async () => {
    api.reviewReportApi.mockRejectedValue(new ApiProblem(404, 'report-not-found'));
    const r = await reviewReport({}, form({ reportId: USER, decision: 'dismiss' }));
    expect(r.error).toBe('Không tìm thấy báo cáo này.');
  });
});

describe('reviewPlaceReport', () => {
  it('đã xử lý: gửi ghi chú, tải lại /admin', async () => {
    const r = await reviewPlaceReport(
      {},
      form({ reportId: USER, decision: 'resolve', note: ' Đã sửa giá ' }),
    );
    expect(r).toMatchObject({ ok: true, notice: 'Đã đánh dấu đã xử lý.' });
    expect(api.reviewPlaceReportApi).toHaveBeenCalledWith(USER, {
      decision: 'resolve',
      note: 'Đã sửa giá',
    });
    expect(revalidatePath).toHaveBeenCalledWith('/admin', 'layout');
  });

  it('id hoặc quyết định sai: không gọi api; đã xử lý trước đó thì tải lại', async () => {
    expect((await reviewPlaceReport({}, form({ reportId: '../x' }))).error).toBe(
      'Không tìm thấy báo cáo này.',
    );
    expect((await reviewPlaceReport({}, form({ reportId: USER, decision: 'delete' }))).error).toBe(
      'Chọn đã xử lý hoặc bỏ qua.',
    );
    expect(api.reviewPlaceReportApi).not.toHaveBeenCalled();
    api.reviewPlaceReportApi.mockRejectedValue(new ApiProblem(409, 'already-reviewed'));
    const r = await reviewPlaceReport({}, form({ reportId: USER, decision: 'dismiss' }));
    expect(r.error).toMatch(/đã được xử lý/);
    expect(revalidatePath).toHaveBeenCalledWith('/admin', 'layout');
  });
});

describe('unhideFromCompanions', () => {
  it('gửi hidden false, tải lại /admin', async () => {
    const r = await unhideFromCompanions({}, form({ userId: USER }));
    expect(r).toMatchObject({ ok: true, notice: 'Đã bỏ ẩn khỏi gợi ý.' });
    expect(api.setCompanionVisibilityApi).toHaveBeenCalledWith(USER, false);
    expect(revalidatePath).toHaveBeenCalledWith('/admin', 'layout');
  });

  it('id không phải uuid: không gọi api', async () => {
    const r = await unhideFromCompanions({}, form({ userId: '../x' }));
    expect(r.error).toBe('Không tìm thấy tài khoản này.');
    expect(api.setCompanionVisibilityApi).not.toHaveBeenCalled();
  });

  it('not-admin, profile-not-found, validation: câu tiếng Việt, không tải lại', async () => {
    const f = form({ userId: USER });
    api.setCompanionVisibilityApi.mockRejectedValue(new ApiProblem(403, 'not-admin'));
    expect((await unhideFromCompanions({}, f)).error).toBe(
      'Tài khoản của bạn không có quyền quản trị.',
    );
    api.setCompanionVisibilityApi.mockRejectedValue(new ApiProblem(404, 'profile-not-found'));
    expect((await unhideFromCompanions({}, f)).error).toBe('Không tìm thấy tài khoản này.');
    api.setCompanionVisibilityApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/hidden']));
    const r = await unhideFromCompanions({}, f);
    expect(r.error).toBe('Yêu cầu không hợp lệ. Tải lại trang rồi thử lại.');
    expect(r.ok).toBeUndefined();
    expect(revalidatePath).not.toHaveBeenCalled();
  });
});

describe('applyBusiness', () => {
  const fields = { businessName: ' Phố Cũ ', contact: '0901', detail: '', placeId: '' };

  it('gửi đơn đã chuẩn hoá và tải lại trang hồ sơ', async () => {
    const r = await applyBusiness({}, form(fields));
    expect(r.ok).toBe(true);
    expect(business.applyBusinessApi).toHaveBeenCalledWith({
      businessName: 'Phố Cũ',
      contact: '0901',
      detail: null,
      placeId: null,
    });
    expect(revalidatePath).toHaveBeenCalledWith('/profile/travel', undefined);
  });

  it('thiếu tên: lỗi ở ô tên, giữ giá trị đã nhập', async () => {
    const r = await applyBusiness({}, form({ ...fields, businessName: ' ' }));
    expect(r.fieldErrors?.businessName).toBe('Nhập tên doanh nghiệp.');
    expect(r.values?.contact).toBe('0901');
    expect(business.applyBusinessApi).not.toHaveBeenCalled();
  });

  it('application-pending, already-verified-business, validation từ api', async () => {
    business.applyBusinessApi.mockRejectedValue(new ApiProblem(409, 'application-pending'));
    expect((await applyBusiness({}, form(fields))).error).toMatch(/đang chờ duyệt/);
    business.applyBusinessApi.mockRejectedValue(new ApiProblem(409, 'already-verified-business'));
    expect((await applyBusiness({}, form(fields))).error).toMatch(/đã là doanh nghiệp/);
    business.applyBusinessApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/placeId']));
    const r = await applyBusiness({}, form({ ...fields, placeId: 'p999' }));
    expect(r.fieldErrors).toEqual({ placeId: 'Địa điểm không hợp lệ.' });
  });
});
