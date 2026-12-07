import { StoredMessage } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import {
  conversationHref,
  conversationParam,
  formatUpdatedAt,
  groupByDay,
  restore,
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

  it('gives every line and card its own id', () => {
    const restored = restore([userText('a'), offers('b'), userText('c'), offers('d')], ids());
    const all = [...restored.lines.map((l) => l.id), restored.offer!.id];
    expect(new Set(all).size).toBe(all.length);
  });

  it('a schedule is the plan, not a line, and never reaches the messages for the model', () => {
    const restored = restore([userText('Mai đi'), offers('Chọn 1 điểm.'), schedules()], ids());
    expect(restored.lines).toHaveLength(2);
    expect(restored.lines.some((l) => l.text === plan.text)).toBe(false);
    expect(restored.plan).toEqual(plan);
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
