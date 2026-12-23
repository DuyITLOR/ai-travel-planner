import { PLACE_REPORT_REASONS } from '@atp/shared';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với api client và phiên giả: test không gọi mạng.
const session = { user: { id: 'me' } as { id: string } | null };
vi.mock('@/lib/supabase/server', () => ({ currentUser: async () => session.user }));
vi.mock('@/lib/supabase/config', () => ({ isSupabaseConfigured: true }));

class ApiProblem extends Error {
  constructor(
    readonly status: number,
    readonly slug: string,
  ) {
    super(`api ${status} ${slug}`);
  }
}
const reportPlaceApi = vi.fn();
vi.mock('@/lib/places/reportApi', () => ({ ApiProblem, reportPlaceApi }));

const { reportPlace } = await import('./reportActions');
const { PLACE_REPORT_REASON_LABEL } = await import('./reportReasons');

function form(fields: Record<string, string>) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) f.append(k, v);
  return f;
}

beforeEach(() => {
  session.user = { id: 'me' };
  reportPlaceApi.mockReset();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('reportPlace', () => {
  it('gửi lỗi và ghi chú đã cắt khoảng trắng', async () => {
    const r = await reportPlace(
      {},
      form({ placeId: 'p012', reason: 'wrong_price', detail: ' Vé 80k ' }),
    );
    expect(r.ok).toBe(true);
    expect(reportPlaceApi).toHaveBeenCalledWith({
      placeId: 'p012',
      reason: 'wrong_price',
      detail: 'Vé 80k',
    });
  });

  it('chưa chọn lỗi, "Lỗi khác" không ghi chú, id sai: báo lỗi, không gọi api', async () => {
    expect((await reportPlace({}, form({ placeId: 'p012' }))).error).toBe('Chọn thông tin bị sai.');
    expect(
      (await reportPlace({}, form({ placeId: 'p012', reason: 'other', detail: ' ' }))).error,
    ).toBe('Nhập ghi chú để quản trị viên biết sai ở đâu.');
    expect((await reportPlace({}, form({ placeId: '../x', reason: 'closed' }))).error).toBe(
      'Địa điểm không hợp lệ.',
    );
    expect(reportPlaceApi).not.toHaveBeenCalled();
  });

  it('chưa đăng nhập: không gọi api', async () => {
    session.user = null;
    const r = await reportPlace({}, form({ placeId: 'p012', reason: 'closed' }));
    expect(r.error).toMatch(/Đăng nhập lại/);
    expect(reportPlaceApi).not.toHaveBeenCalled();
  });

  it('lỗi api thành câu tiếng Việt', async () => {
    const f = form({ placeId: 'p012', reason: 'closed' });
    reportPlaceApi.mockRejectedValue(new ApiProblem(404, 'place-not-found'));
    expect((await reportPlace({}, f)).error).toBe('Không tìm thấy địa điểm này.');
    reportPlaceApi.mockRejectedValue(new ApiProblem(503, 'database-unavailable'));
    expect((await reportPlace({}, f)).error).toBe('Không gửi được. Thử lại sau.');
  });

  it('mọi lỗi đều có nhãn', () => {
    expect(Object.keys(PLACE_REPORT_REASON_LABEL)).toEqual([...PLACE_REPORT_REASONS]);
  });
});
