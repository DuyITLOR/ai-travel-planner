import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  Block,
  Blocks,
  COMPANION_SEARCH_MAX,
  CompanionMatch,
  CompanionSearchQuery,
  CompanionSettings,
  REPORT_DETAIL_MAX,
  REPORT_REASONS,
  Report,
  ReportInput,
  SUGGESTION_REASONS,
  SearchResult,
  Suggestion,
  Suggestions,
} from './companions';

const contract = readFileSync(
  new URL('../../../docs/contract/companions.md', import.meta.url),
  'utf8',
);

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(heading: string): unknown {
  const from = contract.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(contract.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? 'null');
}

const USER = '0b7e1d2c-1111-4222-8333-944455556666';

function suggestion(over: Record<string, unknown> = {}) {
  return {
    userId: USER,
    displayName: 'Minh',
    bio: null,
    avatarPath: null,
    score: 50,
    sharedInterests: [],
    pace: null,
    dailyBudget: null,
    reasons: [],
    ...over,
  };
}

describe('ví dụ trong contract (docs/contract/companions.md mục 3)', () => {
  it('CompanionSettings, Suggestion, Block và Report đều parse được', () => {
    expect(CompanionSettings.parse(exampleAfter('### 3.1 CompanionSettings')).isPublic).toBe(true);
    const s = Suggestion.parse(exampleAfter('### 3.2 Suggestion'));
    expect(s.score).toBe(82);
    expect(s.reasons).toEqual(['interests', 'pace', 'free_times']);
    const block = Block.parse(exampleAfter('### 3.4 Block'));
    expect(Blocks.parse({ items: [block] }).items[0]?.displayName).toBe('Minh');
    expect(Report.parse(exampleAfter('### 3.5 Report')).reason).toBe('spam');
  });

  it('Suggestions nhận ba state và scoredBy null', () => {
    for (const state of ['needs-travel-profile', 'not-public', 'ok']) {
      const r = Suggestions.safeParse({ state, isPublic: false, items: [], scoredBy: null });
      expect(r.success, state).toBe(true);
    }
    const ok = Suggestions.parse({
      state: 'ok',
      isPublic: true,
      items: [suggestion()],
      scoredBy: 'rules',
    });
    expect(ok.items).toHaveLength(1);
  });

  it('mã lý do và lý do báo cáo khớp contract', () => {
    for (const code of [...SUGGESTION_REASONS, ...REPORT_REASONS]) {
      expect(contract, code).toContain(`\`${code}\``);
    }
  });

  it('bỏ qua trường lạ (mục 6)', () => {
    expect(Suggestion.parse(suggestion({ mood: 'vui' })).score).toBe(50);
  });

  it('từ chối điểm 101, -1, 82.5 và chuỗi', () => {
    for (const score of [101, -1, 82.5, '82']) {
      expect(Suggestion.safeParse(suggestion({ score })).success, String(score)).toBe(false);
    }
  });

  it('từ chối state và scoredBy lạ, và hơn 20 gợi ý', () => {
    const base = { state: 'ok', isPublic: true, items: [], scoredBy: 'model' };
    expect(Suggestions.safeParse({ ...base, state: 'hidden' }).success).toBe(false);
    expect(Suggestions.safeParse({ ...base, scoredBy: 'ai' }).success).toBe(false);
    const many = Array.from({ length: 21 }, () => suggestion());
    expect(Suggestions.safeParse({ ...base, items: many }).success).toBe(false);
  });
});

describe('tìm theo tên (mục 3.6, 3.7, 4.6)', () => {
  it('CompanionMatch trong contract parse được và không có score', () => {
    const match = CompanionMatch.parse(exampleAfter('### 3.6 CompanionMatch'));
    expect(match.displayName).toBe('Minh');
    expect(match).not.toHaveProperty('score');
  });

  it('SearchResult nhận ba state, từ chối thiếu hasMore và hơn 20 người', () => {
    for (const state of ['needs-travel-profile', 'not-public', 'ok']) {
      const r = SearchResult.safeParse({ state, isPublic: false, items: [], hasMore: false });
      expect(r.success, state).toBe(true);
    }
    const base = { state: 'ok', isPublic: true, items: [] };
    expect(SearchResult.safeParse(base).success).toBe(false);
    const many = Array.from({ length: 21 }, () => suggestion());
    expect(SearchResult.safeParse({ ...base, items: many, hasMore: true }).success).toBe(false);
    const full = { ...base, items: many.slice(0, 20), hasMore: true };
    expect(SearchResult.parse(full).items).toHaveLength(20);
  });

  it('q bỏ khoảng trắng hai đầu và đếm theo code point', () => {
    expect(CompanionSearchQuery.parse('  Tuấn Kiệt ')).toBe('Tuấn Kiệt');
    expect(CompanionSearchQuery.safeParse('😀'.repeat(COMPANION_SEARCH_MAX)).success).toBe(true);
    expect(CompanionSearchQuery.parse('ấn')).toBe('ấn');
    expect(CompanionSearchQuery.safeParse('😀').success).toBe(false);
  });

  it('từ chối q ngắn, dài và có ký tự điều khiển', () => {
    const long = 'a'.repeat(COMPANION_SEARCH_MAX + 1);
    for (const q of ['', '   ', ' a ', long, 'a\u0000b', 'a\nb']) {
      expect(CompanionSearchQuery.safeParse(q).success, JSON.stringify(q)).toBe(false);
    }
  });
});

describe('ReportInput (mục 4.5)', () => {
  it('nhận lý do đã biết, bỏ khoảng trắng, rỗng là null', () => {
    const r = ReportInput.parse({ userId: USER, reason: 'spam', detail: '  Gửi link lạ\r\n ' });
    expect(r.detail).toBe('Gửi link lạ');
    expect(ReportInput.parse({ userId: USER, reason: 'other', detail: '   ' }).detail).toBeNull();
    expect(ReportInput.parse({ userId: USER, reason: 'other', detail: null }).detail).toBeNull();
  });

  it('từ chối lý do lạ', () => {
    const r = ReportInput.safeParse({ userId: USER, reason: 'rude', detail: null });
    expect(r.success).toBe(false);
  });

  it(`từ chối ghi chú ${REPORT_DETAIL_MAX + 1} ký tự và ký tự điều khiển`, () => {
    const long = 'a'.repeat(REPORT_DETAIL_MAX + 1);
    expect(ReportInput.safeParse({ userId: USER, reason: 'spam', detail: long }).success).toBe(
      false,
    );
    expect(
      ReportInput.safeParse({ userId: USER, reason: 'spam', detail: 'a\u0000b' }).success,
    ).toBe(false);
    const ok = 'a'.repeat(REPORT_DETAIL_MAX);
    expect(ReportInput.safeParse({ userId: USER, reason: 'spam', detail: ok }).success).toBe(true);
  });

  it('từ chối id không phải UUID có gạch', () => {
    for (const userId of ['nope', USER.replaceAll('-', ''), `{${USER}}`]) {
      const r = ReportInput.safeParse({ userId, reason: 'spam', detail: null });
      expect(r.success, userId).toBe(false);
    }
  });
});
