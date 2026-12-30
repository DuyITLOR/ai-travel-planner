import { StoredMessage } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import {
  conversationHref,
  conversationParam,
  formatUpdatedAt,
  groupByDay,
  restore,
  selectionText,
} from './history';

const at = '2026-12-05T02:13:40.101Z';
const ID = '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77';

const request = {
  day: '2026-12-05',
  start: '09:00',
  end: '21:00',
  people: 4,
  budgetPerPersonVnd: 500000,
  interests: ['bảo tàng'],
};
const candidate = {
  placeId: 'p001',
  name: 'Bảo tàng Chứng tích Chiến tranh',
  category: 'museum',
  district: 'Quận 3',
  indoorOutdoor: 'indoor',
  ticketPriceVnd: 60000,
  score: 9,
  reason: 'Hợp sở thích bảo tàng.',
};
const plan = {
  text: 'Lịch 1 điểm.',
  stops: [],
  cost: { perPersonVnd: 0, people: 4, totalVnd: 0, budgetPerPersonVnd: 500000 },
  violations: [],
  complete: true,
  warnings: [],
};
const question = { id: 'people', text: 'Mấy người?', options: ['2 người'], multiple: false };

const msg = (m: Record<string, unknown>) => StoredMessage.parse({ createdAt: at, ...m });
const userText = (text: string) => msg({ role: 'user', kind: 'text', text, payload: null });
const asks = (text: string, questions: unknown[] = []) =>
  msg({ role: 'assistant', kind: 'question', text, payload: { questions } });
const offers = (text: string) =>
  msg({
    role: 'assistant',
    kind: 'candidates',
    text,
    payload: { request, candidates: [candidate], warnings: ['Bỏ p999.'] },
  });
const schedules = () =>
  msg({ role: 'assistant', kind: 'schedule', text: plan.text, payload: plan });
const chosen = { placeIds: ['p001'], pinnedIds: ['p001'], droppedIds: ['p047', 'p060'] };
const selects = (payload: Record<string, string[]> = chosen) =>
  msg({
    role: 'user',
    kind: 'selection',
    text: 'Xếp lịch với 1 điểm: Bảo tàng Chứng tích Chiến tranh. Ghim 1 điểm. Bỏ 2 điểm.',
    payload,
  });
const failsWith = (type: string, status: number) =>
  msg({
    role: 'assistant',
    kind: 'error',
    text: 'Agent chưa trả lời được.',
    payload: { type, status },
  });

const ids = () => {
  let n = 0;
  return () => `h${++n}`;
};

describe('restore (stored messages back into the chat)', () => {
  it('turns text, answers and replies into lines in order', () => {
    const restored = restore(
      [
        userText('Mai đi'),
        asks('Mấy người?'),
        msg({
          role: 'user',
          kind: 'answers',
          text: 'Mấy người?: 4 người',
          payload: [{ question: 'Mấy người?', answer: '4 người' }],
        }),
        offers('Mình chọn 1 điểm.'),
      ],
      ids(),
    );
    expect(restored.lines.map(({ role, text }) => ({ role, text }))).toEqual([
      { role: 'user', text: 'Mai đi' },
      { role: 'assistant', text: 'Mấy người?' },
      { role: 'user', text: 'Mấy người?: 4 người' },
      { role: 'assistant', text: 'Mình chọn 1 điểm.' },
    ]);
    expect(restored.lines[2]!.answers).toEqual([{ question: 'Mấy người?', answer: '4 người' }]);
    expect(restored.lines[0]!.answers).toBeUndefined();
    expect(restored.offer).toMatchObject({
      request,
      candidates: [candidate],
      warnings: ['Bỏ p999.'],
    });
    expect(restored.plan).toBeNull();
    expect(restored.asking).toBeNull();
  });

  it('the offer keeps limitReached, false on an offer stored before it existed', () => {
    const hit = msg({
      role: 'assistant',
      kind: 'candidates',
      text: 'Hết giới hạn.',
      payload: { request, candidates: [candidate], warnings: [], limitReached: true },
    });
    expect(restore([userText('Mai đi'), hit], ids()).offer!.limitReached).toBe(true);
    expect(restore([userText('Mai đi'), offers('Cũ.')], ids()).offer!.limitReached).toBe(false);
  });

  it('gives every line and card its own id', () => {
    const restored = restore([userText('a'), offers('b'), userText('c'), offers('d')], ids());
    const all = [...restored.lines.map((l) => l.id), restored.offer!.id];
    expect(new Set(all).size).toBe(all.length);
  });

  it('a schedule is the plan, not a line, and never reaches the messages for the model', () => {
    const restored = restore([userText('Mai đi'), offers('Chọn 1 điểm.'), schedules()], ids());
    expect(restored.lines).toHaveLength(2);
    expect(restored.lines.some((l) => l.text === plan.text)).toBe(false);
    // Stored before limitReached, ruleWarnings, advice, toolCalls, seconds, repairRounds and
    // violationsBlocked existed: read back as false, [], [], 0, 0, 0 and [] (contract section 3
    // ScheduleReply).
    expect(restored.plan).toEqual({
      ...plan,
      limitReached: false,
      ruleWarnings: [],
      advice: [],
      toolCalls: 0,
      seconds: 0,
      repairRounds: 0,
      violationsBlocked: [],
    });
    expect(restored.offer).not.toBeNull();
  });

  it('keeps only the latest offer, and drops a plan made before it', () => {
    const restored = restore(
      [userText('a'), offers('cũ'), schedules(), userText('b'), offers('mới')],
      ids(),
    );
    expect(restored.plan).toBeNull();
    expect(restored.lines.at(-1)!.text).toBe('mới');
    expect(restored.offer!.id).not.toBe(restored.lines.at(-1)!.id);
  });

  it('the cards hang under their own Agent line, so a later selection comes after them', () => {
    const restored = restore(
      [userText('a'), offers('cũ'), userText('b'), offers('mới'), selects()],
      ids(),
    );
    const at = restored.lines.findIndex((l) => l.id === restored.offer!.lineId);
    expect(restored.lines[at]!.text).toBe('mới');
    expect(restored.lines[at + 1]!.selection).toBe(true);
  });

  it('shows the question form only when the conversation ends on it', () => {
    expect(restore([userText('a'), asks('Mấy người?', [question])], ids()).asking).toMatchObject({
      questions: [question],
    });
    expect(
      restore([userText('a'), asks('Mấy người?', [question]), userText('4')], ids()).asking,
    ).toBeNull();
    expect(restore([userText('a'), asks('Ngày nào?')], ids()).asking).toBeNull();
  });

  it('an empty conversation restores to the empty chat', () => {
    expect(restore([], ids())).toEqual({
      lines: [],
      offer: null,
      plan: null,
      asking: null,
      failure: null,
      lastSelection: null,
    });
  });

  it('an error message (section 4.1) is a failure, not a line, and only when it is the last', () => {
    const fails = msg({
      id: 12,
      role: 'assistant',
      kind: 'error',
      text: 'Agent chưa trả lời được, bạn thử lại nhé.',
      payload: { type: 'agent-failed', status: 502 },
      contextTokens: null,
    });
    const restored = restore([userText('Mai đi'), fails], ids());
    expect(restored.failure).toEqual({
      type: 'agent-failed',
      status: 502,
      text: 'Agent chưa trả lời được, bạn thử lại nhé.',
    });
    expect(restored.lines.map((l) => l.text)).toEqual(['Mai đi']);
    expect(restore([userText('Mai đi'), fails, userText('Lại'), asks('x')], ids()).failure).toBe(
      null,
    );
  });
});

describe('restore: the selection of section 4.2 (4.7 kind selection)', () => {
  it('is a line marked as a selection, and puts its pins and drops back on the cards', () => {
    const restored = restore(
      [userText('Mai đi'), offers('Chọn 1 điểm.'), selects(), schedules()],
      ids(),
    );
    expect(restored.lines.map(({ role, text, selection }) => ({ role, text, selection }))).toEqual([
      { role: 'user', text: 'Mai đi', selection: undefined },
      { role: 'assistant', text: 'Chọn 1 điểm.', selection: undefined },
      {
        role: 'user',
        text: 'Xếp lịch với 1 điểm: Bảo tàng Chứng tích Chiến tranh. Ghim 1 điểm. Bỏ 2 điểm.',
        selection: true,
      },
    ]);
    expect(restored.offer!.choices).toEqual({ p001: 'pinned', p047: 'dropped', p060: 'dropped' });
    // Stored before limitReached, ruleWarnings, advice, toolCalls, seconds, repairRounds and
    // violationsBlocked existed: read back as false, [], [], 0, 0, 0 and [] (contract section 3
    // ScheduleReply).
    expect(restored.plan).toEqual({
      ...plan,
      limitReached: false,
      ruleWarnings: [],
      advice: [],
      toolCalls: 0,
      seconds: 0,
      repairRounds: 0,
      violationsBlocked: [],
    });
    // The schedule came: nothing to send again.
    expect(restored.lastSelection).toBeNull();
  });

  it('the latest selection gives the choices; a new offer starts without any', () => {
    const later = { placeIds: ['p001'], pinnedIds: [], droppedIds: [] };
    expect(
      restore([offers('a'), selects(), schedules(), selects(later)], ids()).offer!.choices,
    ).toEqual({});
    expect(restore([offers('a'), selects(), offers('b')], ids()).offer!.choices).toBeUndefined();
  });

  it('lastSelection when the conversation ends on a selection, or a selection then an error', () => {
    const turn = { request, ...chosen };
    expect(restore([userText('a'), offers('b'), selects()], ids()).lastSelection).toEqual(turn);
    const failed = restore(
      [userText('a'), offers('b'), selects(), failsWith('agent-failed', 502)],
      ids(),
    );
    expect(failed.lastSelection).toEqual(turn);
    expect(failed.failure).toMatchObject({ type: 'agent-failed', status: 502 });
    expect(failed.lines.at(-1)!.selection).toBe(true);
    // A text turn after it, or its error followed by more talk: a 4.1 turn, not this one.
    expect(
      restore([offers('b'), selects(), failsWith('internal', 500), userText('Lại')], ids())
        .lastSelection,
    ).toBeNull();
    expect(
      restore([offers('b'), selects(), userText('Thôi'), failsWith('internal', 500)], ids())
        .lastSelection,
    ).toBeNull();
    // No offer before it: no request to send again.
    expect(restore([selects()], ids()).lastSelection).toBeNull();
  });
});

describe('selectionText (the 4.7 template the server writes)', () => {
  it('matches the example of the contract', () => {
    expect(
      selectionText(
        [
          'Bảo tàng Chứng tích Chiến tranh',
          'Bánh mì Huỳnh Hoa',
          'Cà phê Vợt Cheo Leo',
          'Bảo tàng Lực lượng Vũ trang miền Đông Nam Bộ',
          'Bảo tàng Lịch sử Thành phố Hồ Chí Minh',
          'Chill Skybar',
          'Yoko Cafe',
        ],
        1,
        3,
      ),
    ).toBe(
      'Xếp lịch với 7 điểm: Bảo tàng Chứng tích Chiến tranh, Bánh mì Huỳnh Hoa, Cà phê Vợt Cheo Leo, Bảo tàng Lực lượng Vũ trang miền Đông Nam Bộ, Bảo tàng Lịch sử Thành phố Hồ Chí Minh và 2 điểm khác. Ghim 1 điểm. Bỏ 3 điểm.',
    );
  });

  it('leaves out the pin and drop sentences at 0, and names five at most', () => {
    expect(selectionText(['A'], 0, 0)).toBe('Xếp lịch với 1 điểm: A.');
    expect(selectionText(['A', 'B', 'C', 'D', 'E'], 0, 2)).toBe(
      'Xếp lịch với 5 điểm: A, B, C, D, E. Bỏ 2 điểm.',
    );
    expect(selectionText(['A', 'B', 'C', 'D', 'E', 'F'], 3, 0)).toBe(
      'Xếp lịch với 6 điểm: A, B, C, D, E và 1 điểm khác. Ghim 3 điểm.',
    );
  });

  it('cuts each name to 60 characters, an emoji counting once, and stays short', () => {
    const cut = selectionText(['😀'.repeat(70)], 0, 0);
    expect(cut).toBe(`Xếp lịch với 1 điểm: ${'😀'.repeat(60)}.`);
    const long = selectionText(
      Array.from({ length: 12 }, () => 'ệ'.repeat(500)),
      12,
      12,
    );
    expect(Array.from(long).length).toBeLessThanOrEqual(2000);
  });
});

describe('conversation address (?c=)', () => {
  it('builds the address of a conversation and of the empty chat', () => {
    expect(conversationHref(ID)).toBe(`/trips/new?c=${ID}`);
    expect(conversationHref(null)).toBe('/trips/new');
  });

  it('keeps only a hyphenated uuid from the query', () => {
    expect(conversationParam(ID)).toBe(ID);
    for (const bad of [
      undefined,
      [ID, ID],
      '',
      'nope',
      '5b1f8f0e2c6a4d7e9a430f6c2d1e8b77',
      `{${ID}}`,
      `${ID}/../x`,
    ]) {
      expect(conversationParam(bad), JSON.stringify(bad)).toBeNull();
    }
  });
});

describe('formatUpdatedAt', () => {
  it('shows UTC timestamps in Ho Chi Minh City time', () => {
    expect(formatUpdatedAt('2026-12-05T02:14:09.512Z')).toBe('09:14 05/12');
    // 17:30 UTC is already the next day in Vietnam.
    expect(formatUpdatedAt('2026-12-04T17:30:00.000Z')).toBe('00:30 05/12');
  });

  it('shows nothing for a timestamp it cannot read', () => {
    expect(formatUpdatedAt('not a date')).toBe('');
  });
});

describe('groupByDay (history list sections)', () => {
  // 10:00 on 05/12 in Ho Chi Minh City.
  const now = new Date('2026-12-05T03:00:00.000Z');
  const at = (id: string, updatedAt: string) => ({ id, updatedAt });

  it('splits by Ho Chi Minh City calendar day, keeping the order and leaving out empty groups', () => {
    const groups = groupByDay(
      [
        at('a', '2026-12-04T17:30:00.000Z'), // 00:30 on 05/12: today, though still 04/12 in UTC
        at('b', '2026-12-04T16:59:00.000Z'), // 23:59 on 04/12: yesterday
        at('c', '2026-11-28T03:00:00.000Z'), // 7 days ago
        at('d', '2026-10-01T03:00:00.000Z'),
      ],
      now,
    );
    expect(groups.map((g) => [g.label, g.items.map((i) => i.id)])).toEqual([
      ['Hôm nay', ['a']],
      ['Hôm qua', ['b']],
      ['7 ngày trước', ['c']],
      ['Cũ hơn', ['d']],
    ]);
  });

  it('a date it cannot read is old, a date in the future is today, nothing is no group', () => {
    expect(groupByDay([at('x', 'nope'), at('y', '2027-01-01T00:00:00.000Z')], now)).toEqual([
      { label: 'Hôm nay', items: [at('y', '2027-01-01T00:00:00.000Z')] },
      { label: 'Cũ hơn', items: [at('x', 'nope')] },
    ]);
    expect(groupByDay([], now)).toEqual([]);
  });
});
