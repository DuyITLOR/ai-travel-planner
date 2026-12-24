import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { API_URL } from '@/lib/api';

// fetch và phiên Supabase là giả: test không gọi mạng.
vi.mock('@/lib/supabase/server', () => ({
  supabaseServer: async () => ({
    auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  }),
}));

const { fetchConversationPlaceReports, fetchPlanSessions } = await import('./api');
const { reportPlaceApi } = await import('@/lib/places/reportApi');

const fetchMock = vi.fn();
beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const ITINERARY = '0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b';
const CHAT = '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77';
const placeReport = {
  id: '3e9b0000-0000-4000-8000-000000000001',
  placeId: 'p012',
  reason: 'too_far',
  detail: null,
  status: 'open',
  createdAt: '2026-12-23T09:00:00.000000Z',
  updatedAt: '2026-12-23T09:00:00.000000Z',
};

describe('báo từ một lịch (admin.md 4.3)', () => {
  it('gửi itineraryId khi báo từ một lịch', async () => {
    fetchMock.mockResolvedValueOnce(json(placeReport, 201));
    await reportPlaceApi({
      placeId: 'p012',
      reason: 'too_far',
      detail: null,
      itineraryId: ITINERARY,
    });
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe(`${API_URL}/places/p012/reports`);
    expect(JSON.parse(String(init?.body))).toEqual({
      reason: 'too_far',
      detail: null,
      itineraryId: ITINERARY,
    });
  });

  it('không gửi itineraryId khi báo từ trang địa điểm', async () => {
    fetchMock.mockResolvedValueOnce(json(placeReport, 201));
    await reportPlaceApi({ placeId: 'p012', reason: 'closed', detail: null });
    expect(JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body))).toEqual({
      reason: 'closed',
      detail: null,
    });
  });
});

describe('admin: báo cáo của một cuộc chat và phiên lập lịch', () => {
  it('5.11 đọc báo cáo theo conversationId', async () => {
    fetchMock.mockResolvedValueOnce(json({ reports: [] }));
    await fetchConversationPlaceReports(CHAT);
    expect(fetchMock.mock.calls[0]?.[0]).toBe(
      `${API_URL}/admin/place-reports?conversationId=${CHAT}`,
    );
  });

  it('5.17 đọc phiên của cửa sổ và parse response', async () => {
    fetchMock.mockResolvedValueOnce(
      json({
        from: '2026-12-22T09:00:00.000000Z',
        to: '2026-12-23T09:00:00.000000Z',
        hours: 24,
        sessions: [],
        medianSeconds: { agent: null, manual: null },
        agentToManual: null,
      }),
    );
    const data = await fetchPlanSessions(24);
    expect(fetchMock.mock.calls[0]?.[0]).toBe(`${API_URL}/admin/plan-sessions?hours=24`);
    expect(data.sessions).toEqual([]);
  });

  it('5.17 từ chối một tỉ số âm', async () => {
    fetchMock.mockResolvedValueOnce(
      json({
        from: 'a',
        to: 'b',
        hours: 24,
        sessions: [],
        medianSeconds: { agent: 1, manual: 2 },
        agentToManual: -1,
      }),
    );
    await expect(fetchPlanSessions(24)).rejects.toThrow();
  });
});
