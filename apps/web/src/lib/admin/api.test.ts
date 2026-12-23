import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { ApiProblem } = await import('@/lib/api-server');
const {
  fetchAdminOverview,
  fetchAdminPlaceReports,
  fetchAdminPosts,
  fetchAdminReports,
  reviewApplicationApi,
  reviewPlaceReportApi,
  reviewPostApi,
  reviewReportApi,
  setBusinessApi,
} = await import('./api');
const { reportPlaceApi } = await import('@/lib/places/reportApi');
const { fetchMyApplication, applyBusinessApi } = await import('@/lib/business/api');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const problem = (slug: string, status: number) =>
  json({ type: `https://atp.example/problems/${slug}`, title: slug, status, detail: 'x' }, status);

const USER = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const POST = '11111111-2222-4333-8444-555555555555';
const author = { id: USER, displayName: 'Linh', avatarPath: null, isVerifiedBusiness: true };
const adminPost = {
  id: POST,
  kind: 'promo',
  status: 'approved',
  reviewNote: null,
  body: 'Giảm giá',
  imagePaths: [],
  imagePath: null,
  createdAt: '2026-12-22T09:00:00.123456Z',
  author,
  place: null,
  likeCount: 0,
  likedByMe: false,
  comments: [],
  reviewedAt: '2026-12-22T10:00:00.000000Z',
  reviewedBy: USER,
};
const application = {
  id: '5c2e0000-1111-4222-8333-944455556666',
  status: 'pending',
  businessName: 'Phố Cũ',
  contact: '0901',
  detail: null,
  placeId: null,
  reviewNote: null,
  reviewedAt: null,
  createdAt: '2026-12-22T09:00:00.123456Z',
};

function lastCall() {
  const [url, init] = fetchMock.mock.calls.at(-1)!;
  return { url, init };
}

describe('admin api client', () => {
  it('overview: GET kèm token, parse bằng schema', async () => {
    const body = { pendingPosts: 1, pendingApplications: 2, openReports: 3, openPlaceReports: 4 };
    fetchMock.mockResolvedValue(json(body));
    await expect(fetchAdminOverview()).resolves.toEqual(body);
    expect(lastCall().url).toBe(`${API_URL}/admin/overview`);
    expect(lastCall().init.headers).toEqual({ authorization: 'Bearer tok' });
  });

  it('danh sách bài theo trạng thái và trang', async () => {
    fetchMock.mockResolvedValue(json({ posts: [adminPost], nextBefore: null }));
    const page = await fetchAdminPosts('approved', '2026-12-22T09:00:00.123456Z');
    expect(page.posts[0]?.reviewedBy).toBe(USER);
    expect(lastCall().url).toBe(
      `${API_URL}/admin/posts?status=approved&before=2026-12-22T09%3A00%3A00.123456Z`,
    );
  });

  it('từ chối response thiếu reportedHidden', async () => {
    fetchMock.mockResolvedValue(json({ reports: [{ id: 'r', status: 'open' }] }));
    await expect(fetchAdminReports('open')).rejects.toThrow();
    expect(lastCall().url).toBe(`${API_URL}/admin/reports?status=open`);
  });

  it('duyệt bài: POST quyết định và lý do; id được mã hoá', async () => {
    fetchMock.mockResolvedValue(json({ ...adminPost, status: 'rejected', reviewNote: 'Sai' }));
    await reviewPostApi(POST, { decision: 'reject', note: 'Sai' });
    expect(lastCall().url).toBe(`${API_URL}/admin/posts/${POST}/review`);
    expect(lastCall().init.method).toBe('POST');
    expect(JSON.parse(lastCall().init.body)).toEqual({ decision: 'reject', note: 'Sai' });

    await reviewPostApi('../overview', { decision: 'approve', note: null }).catch(() => undefined);
    expect(lastCall().url).toBe(`${API_URL}/admin/posts/..%2Foverview/review`);
  });

  it('duyệt đơn và xử lý báo cáo gửi đúng body', async () => {
    fetchMock.mockResolvedValue(json({ ...application, status: 'approved', applicant: author }));
    await reviewApplicationApi(application.id, { decision: 'approve', note: null });
    expect(lastCall().url).toBe(`${API_URL}/admin/business-applications/${application.id}/review`);

    fetchMock.mockResolvedValue(problem('report-not-found', 404));
    await reviewReportApi(USER, { decision: 'resolve', hideProfile: true, note: null }).catch(
      () => undefined,
    );
    expect(JSON.parse(lastCall().init.body)).toEqual({
      decision: 'resolve',
      hideProfile: true,
      note: null,
    });
  });

  it('báo cáo địa điểm: gửi, xem, xử lý đúng đường dẫn và body', async () => {
    fetchMock.mockResolvedValue(problem('place-not-found', 404));
    await reportPlaceApi({ placeId: 'p012', reason: 'closed', detail: null }).catch(
      () => undefined,
    );
    expect(lastCall().url).toBe(`${API_URL}/places/p012/reports`);
    expect(lastCall().init.method).toBe('POST');
    expect(JSON.parse(lastCall().init.body)).toEqual({ reason: 'closed', detail: null });

    fetchMock.mockResolvedValue(json({ reports: [] }));
    await expect(fetchAdminPlaceReports('open')).resolves.toEqual({ reports: [] });
    expect(lastCall().url).toBe(`${API_URL}/admin/place-reports?status=open`);

    fetchMock.mockResolvedValue(problem('report-not-found', 404));
    await reviewPlaceReportApi(USER, { decision: 'dismiss', note: null }).catch(() => undefined);
    expect(lastCall().url).toBe(`${API_URL}/admin/place-reports/${USER}/review`);
    expect(JSON.parse(lastCall().init.body)).toEqual({ decision: 'dismiss', note: null });
  });

  it('thu hồi doanh nghiệp: PUT isVerifiedBusiness false', async () => {
    fetchMock.mockResolvedValue(json({ userId: USER, isVerifiedBusiness: false }));
    await setBusinessApi(USER, false);
    expect(lastCall().url).toBe(`${API_URL}/admin/users/${USER}/business`);
    expect(lastCall().init.method).toBe('PUT');
    expect(JSON.parse(lastCall().init.body)).toEqual({ isVerifiedBusiness: false });
  });

  it('not-admin và already-reviewed thành ApiProblem theo type', async () => {
    fetchMock.mockResolvedValue(problem('not-admin', 403));
    await expect(fetchAdminOverview()).rejects.toMatchObject({ status: 403, slug: 'not-admin' });
    fetchMock.mockResolvedValue(problem('already-reviewed', 409));
    const err = await reviewPostApi(POST, { decision: 'approve', note: null }).catch(
      (e: unknown) => e,
    );
    expect(err).toBeInstanceOf(ApiProblem);
    expect(err).toMatchObject({ status: 409, slug: 'already-reviewed' });
  });
});

describe('business application api client', () => {
  it('đọc đơn mới nhất hoặc null', async () => {
    fetchMock.mockResolvedValue(json({ application: null }));
    await expect(fetchMyApplication()).resolves.toBeNull();
    fetchMock.mockResolvedValue(json({ application }));
    await expect(fetchMyApplication()).resolves.toMatchObject({ businessName: 'Phố Cũ' });
    expect(lastCall().url).toBe(`${API_URL}/me/business-application`);
  });

  it('nộp đơn: POST body đã chuẩn hoá; application-pending thành ApiProblem', async () => {
    fetchMock.mockResolvedValue(json(application, 201));
    const input = { businessName: 'Phố Cũ', contact: '0901', detail: null, placeId: null };
    await applyBusinessApi(input);
    expect(lastCall().init.method).toBe('POST');
    expect(JSON.parse(lastCall().init.body)).toEqual(input);

    fetchMock.mockResolvedValue(problem('application-pending', 409));
    await expect(applyBusinessApi(input)).rejects.toMatchObject({ slug: 'application-pending' });
  });
});
