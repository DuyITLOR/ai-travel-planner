import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { AdminPlaceReport, PLACE_REPORT_REASONS, PlaceReportInput, PlanSessions } from './admin';
import { Itinerary, PlanSessionOpened } from './itinerary';

const read = (name: string) =>
  readFileSync(new URL(`../../../docs/contract/${name}`, import.meta.url), 'utf8');
const itineraries = read('itineraries.md');
const admin = read('admin.md');

/** Khối ```json đầu tiên sau tiêu đề `heading` của `doc`. */
function exampleAfter(doc: string, heading: string): Record<string, unknown> {
  const from = doc.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(doc.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? '{}') as Record<string, unknown>;
}

describe('itineraries.md 3.1: sửa cùng nhau', () => {
  const example = exampleAfter(itineraries, '### 3.1');

  it('đọc được version, updatedBy và canEdit của ví dụ', () => {
    const parsed = Itinerary.parse(example);
    expect(parsed.version).toBe(example.version);
    expect(parsed.canEdit).toBe(example.canEdit);
    expect(parsed.updatedBy).toEqual(example.updatedBy);
  });

  it('đọc được lịch lưu trước khi có version', () => {
    const old = Object.fromEntries(
      Object.entries(example).filter(([k]) => !['version', 'updatedBy', 'canEdit'].includes(k)),
    );
    expect(Itinerary.safeParse(old).success).toBe(true);
  });

  it('từ chối version 0, lẻ hay quá 2^53 − 1', () => {
    for (const version of [0, 1.5, Number.MAX_SAFE_INTEGER + 1, '2']) {
      expect(Itinerary.safeParse({ ...example, version }).success).toBe(false);
    }
  });
});

describe('itineraries.md 4.8: mở phiên lập lịch', () => {
  it('đọc được ví dụ 201', () => {
    const example = exampleAfter(itineraries, '### 4.8');
    expect(PlanSessionOpened.parse(example).id).toBe(example.id);
  });

  it('từ chối id không phải UUID', () => {
    expect(
      PlanSessionOpened.safeParse({ id: 'x', openedAt: '2026-12-23T09:00:00.000Z' }).success,
    ).toBe(false);
  });
});

describe('admin.md 4.3: báo từ một lịch', () => {
  it('lý do của web đúng bảng lý do của contract', () => {
    const section = admin.slice(admin.indexOf('### 4.3'));
    const table = section.split('| `reason`            |')[1] ?? '';
    const reasons = table
      .split('\n')
      .slice(2)
      .filter((l, i, all) => all.slice(0, i + 1).every((x) => x.startsWith('|')))
      .map((l) => l.split('`')[1]);
    expect(reasons).toEqual([...PLACE_REPORT_REASONS]);
  });

  it('itineraryId rỗng là báo từ trang địa điểm, UUID là báo từ lịch', () => {
    const base = { placeId: 'p001', reason: 'too_far', detail: null };
    expect(PlaceReportInput.parse(base).itineraryId).toBeUndefined();
    expect(PlaceReportInput.parse({ ...base, itineraryId: '' }).itineraryId).toBeUndefined();
    expect(PlaceReportInput.parse({ ...base, itineraryId: null }).itineraryId).toBeUndefined();
    const id = '0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b';
    expect(PlaceReportInput.parse({ ...base, itineraryId: id }).itineraryId).toBe(id);
    expect(PlaceReportInput.safeParse({ ...base, itineraryId: 'abc' }).success).toBe(false);
  });

  it('AdminPlaceReport đọc liên kết tới lịch, null, hay thiếu (báo cáo cũ)', () => {
    const report = {
      id: '3e9b0000-0000-4000-8000-000000000001',
      status: 'open',
      reason: 'too_far',
      detail: null,
      place: { id: 'p012', name: 'Bảo tàng Mỹ thuật' },
      reporter: {
        id: '6f1c2a9e-1b0d-4c8e-9f3a-2d7b5e4c1a00',
        displayName: 'Linh',
        avatarPath: null,
        isVerifiedBusiness: false,
      },
      createdAt: '2026-12-23T09:00:00.000000Z',
      updatedAt: '2026-12-23T09:00:00.000000Z',
      resolutionNote: null,
      resolvedAt: null,
    };
    expect(AdminPlaceReport.safeParse(report).success).toBe(true);
    const linked = AdminPlaceReport.parse({
      ...report,
      itineraryId: '0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b',
      conversationId: '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77',
    });
    expect(linked.conversationId).toBe('5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77');
    expect(
      AdminPlaceReport.safeParse({ ...report, itineraryId: null, conversationId: null }).success,
    ).toBe(true);
    expect(AdminPlaceReport.safeParse({ ...report, conversationId: 'abc' }).success).toBe(false);
  });
});

describe('admin.md 5.17: phiên lập lịch', () => {
  const example = exampleAfter(admin, '### 5.17');

  it('đọc được ví dụ', () => {
    const parsed = PlanSessions.parse(example);
    expect(parsed.sessions).toHaveLength(1);
    expect(parsed.sessions[0]?.mode).toBe('agent');
    expect(parsed.medianSeconds.agent).toBe(192.333);
  });

  it('phiên chưa lưu có null ở mọi trường của lúc lưu', () => {
    const [session] = example.sessions as Record<string, unknown>[];
    const open = {
      ...session,
      mode: null,
      savedAt: null,
      elapsedMs: null,
      edits: null,
      itineraryId: null,
      conversationId: null,
    };
    const body = { ...example, sessions: [open], medianSeconds: { agent: null, manual: null } };
    expect(PlanSessions.safeParse({ ...body, agentToManual: null }).success).toBe(true);
  });

  it('từ chối số đếm âm hay lẻ và cửa sổ ngoài 1–168 giờ', () => {
    const [session] = example.sessions as Record<string, unknown>[];
    const withSession = (s: Record<string, unknown>) => ({ ...example, sessions: [s] });
    expect(PlanSessions.safeParse(withSession({ ...session, edits: -1 })).success).toBe(false);
    expect(PlanSessions.safeParse(withSession({ ...session, elapsedMs: 1.5 })).success).toBe(false);
    expect(PlanSessions.safeParse({ ...example, hours: 169 }).success).toBe(false);
  });
});
