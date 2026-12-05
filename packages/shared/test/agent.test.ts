import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  AGENT_PROBLEMS,
  AgentContext,
  AgentQuestion,
  AgentViolation,
  Candidate,
  Conversation,
  ConversationList,
  ScheduleReply,
  StoredMessage,
  SuggestReply,
  TripRequest,
} from '../src';

const contract = readFileSync(
  fileURLToPath(new URL('../../../docs/contract/agent.md', import.meta.url)),
  'utf8',
);

// `\r?`: a Windows checkout may have CRLF line endings.
const examples: Record<string, unknown>[] = [
  ...contract.matchAll(/```json\r?\n([\s\S]*?)```/g),
].map((m) => JSON.parse(m[1]!));
const find = (pred: (e: Record<string, unknown>) => boolean) => {
  const found = examples.find(pred);
  if (!found) throw new Error('example not found in docs/contract/agent.md');
  return found;
};

const scheduleExample = () => find((e) => 'stops' in e && 'complete' in e);

describe('agent contract (docs/contract/agent.md)', () => {
  it('every json example of the contract parses', () => {
    expect(examples.length).toBeGreaterThanOrEqual(8);
  });

  it('the section 3 examples parse with their schemas', () => {
    expect(TripRequest.safeParse(find((e) => 'budgetPerPersonVnd' in e)).success).toBe(true);
    expect(Candidate.safeParse(find((e) => 'score' in e && !('kind' in e))).success).toBe(true);
    const schedule = ScheduleReply.safeParse(scheduleExample());
    expect(schedule.success, JSON.stringify(schedule.error?.issues)).toBe(true);
    expect(AgentViolation.safeParse(find((e) => 'rule' in e)).success).toBe(true);
  });

  it('both 200 shapes of section 4.1 parse as SuggestReply', () => {
    const replies = examples.filter((e) => 'kind' in e);
    expect(replies.map((r) => r.kind).sort()).toEqual(['candidates', 'question']);
    for (const r of replies) {
      const parsed = SuggestReply.safeParse(r);
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    }
  });

  it('AGENT_PROBLEMS is the problem table of section 2: slug, status, title, extra', () => {
    const section2 = contract.slice(contract.indexOf('## 2.'), contract.indexOf('## 3.'));
    const rows = [
      ...section2.matchAll(/^\| `([a-z-]+)`\s*\|\s*(\d{3})\s*\|([^|]+)\|[^|]*\|([^|]*)\|/gm),
    ];
    const fromDoc = Object.fromEntries(
      rows.map((m) => {
        const extra = /^\s*`([A-Za-z]+)`/.exec(m[4]!)?.[1];
        return [m[1], { status: Number(m[2]), title: m[3]!.trim(), ...(extra ? { extra } : {}) }];
      }),
    );
    expect(fromDoc).toEqual(AGENT_PROBLEMS);
  });
});

describe('agent schemas', () => {
  it('rejects an amount that is a float, negative or above 2^53 - 1', () => {
    const example = scheduleExample() as { cost: Record<string, number> };
    for (const bad of [166000.5, -1, Number.MAX_SAFE_INTEGER + 2]) {
      const reply = { ...example, cost: { ...example.cost, perPersonVnd: bad } };
      expect(ScheduleReply.safeParse(reply).success).toBe(false);
    }
    expect(
      AgentViolation.safeParse({ rule: 'over-budget', message: 'x', amountVnd: 1.5 }).success,
    ).toBe(false);
  });

  it('accepts a rule code it does not know, with or without placeId', () => {
    expect(
      AgentViolation.safeParse({ rule: 'rain-outdoor', message: 'Trời mưa.', placeId: 'p010' })
        .success,
    ).toBe(true);
    expect(AgentViolation.safeParse({ rule: 'something-new', message: 'x' }).success).toBe(true);
    expect(AgentViolation.safeParse({ rule: 'x', message: 'x', placeId: null }).success).toBe(
      false,
    );
  });

  it('complete is true exactly when there is no violation', () => {
    const example = scheduleExample();
    expect(ScheduleReply.safeParse({ ...example, complete: false }).success).toBe(false);
    const draft = {
      ...example,
      complete: false,
      violations: [{ rule: 'overlap', message: 'Chồng giờ.', placeId: 'p091' }],
    };
    expect(ScheduleReply.safeParse(draft).success).toBe(true);
  });

  it('a trip request keeps its rules: real shape, end after start, 1..20 people', () => {
    const base = find((e) => 'budgetPerPersonVnd' in e);
    expect(TripRequest.safeParse({ ...base, end: '08:00' }).success).toBe(false);
    expect(TripRequest.safeParse({ ...base, start: '9:00' }).success).toBe(false);
    expect(TripRequest.safeParse({ ...base, people: 21 }).success).toBe(false);
    expect(TripRequest.safeParse({ ...base, budgetPerPersonVnd: 0.5 }).success).toBe(false);
  });

  it('ignores fields it does not know', () => {
    const reply = { ...scheduleExample(), weather: { rain: 0.1 } };
    expect(ScheduleReply.safeParse(reply).success).toBe(true);
  });
});

describe('agent questions (section 3 Question, 4.1 questions)', () => {
  const questionExample = () => find((e) => 'options' in e && !('kind' in e));
  const replyExample = () => find((e) => e.kind === 'question');

  it('the Question block and the question example of the contract parse', () => {
    const question = AgentQuestion.safeParse(questionExample());
    expect(question.success, JSON.stringify(question.error?.issues)).toBe(true);
    const reply = SuggestReply.safeParse(replyExample());
    expect(reply.success, JSON.stringify(reply.error?.issues)).toBe(true);
    expect(reply.data?.kind === 'question' && reply.data.questions.length).toBeGreaterThan(0);
  });

  it('rejects five questions, an option of 41 characters and seven options', () => {
    const q = questionExample();
    const reply = { kind: 'question', text: 'x' };
    expect(SuggestReply.safeParse({ ...reply, questions: [q, q, q, q] }).success).toBe(true);
    expect(SuggestReply.safeParse({ ...reply, questions: [q, q, q, q, q] }).success).toBe(false);
    expect(AgentQuestion.safeParse({ ...q, options: ['a'.repeat(40)] }).success).toBe(true);
    expect(AgentQuestion.safeParse({ ...q, options: ['a'.repeat(41)] }).success).toBe(false);
    // An astral emoji is 2 UTF-16 units, as the api counts.
    expect(AgentQuestion.safeParse({ ...q, options: ['😀'.repeat(21)] }).success).toBe(false);
    expect(
      AgentQuestion.safeParse({ ...q, options: Array.from({ length: 7 }, (_, i) => `a${i}`) })
        .success,
    ).toBe(false);
    expect(AgentQuestion.safeParse({ ...q, text: '' }).success).toBe(false);
    expect(AgentQuestion.safeParse({ ...q, text: 'a'.repeat(121) }).success).toBe(false);
  });

  it('a question without questions (an older api) parses with questions: []', () => {
    const parsed = SuggestReply.parse({ kind: 'question', text: 'Ngày nào?' });
    expect(parsed).toEqual({
      kind: 'question',
      text: 'Ngày nào?',
      questions: [],
      context: null,
      conversationId: null,
    });
  });
});

describe('agent context (section 4.1 context)', () => {
  const replies = () => examples.filter((e) => 'kind' in e);

  it('both 200 examples carry context and parse with it', () => {
    for (const r of replies()) {
      const parsed = SuggestReply.parse(r);
      expect(parsed.context).toEqual(r.context);
      expect(parsed.context).not.toBeNull();
    }
  });

  it('a reply with context: null keeps null; without context (an older api) it is null', () => {
    for (const r of replies()) {
      expect(SuggestReply.parse({ ...r, context: null }).context).toBeNull();
      const older = Object.fromEntries(Object.entries(r).filter(([k]) => k !== 'context'));
      expect(SuggestReply.parse(older).context).toBeNull();
    }
  });

  it('rejects negative or float tokens, a limit below 1 and numbers over 2^53 - 1', () => {
    for (const bad of [
      { tokens: -1, limit: 65536 },
      { tokens: 1.5, limit: 65536 },
      { tokens: '3120', limit: 65536 },
      { tokens: Number.MAX_SAFE_INTEGER + 2, limit: 65536 },
      { tokens: 10, limit: 0 },
      { tokens: 10, limit: 0.5 },
      { tokens: 10 },
    ]) {
      expect(AgentContext.safeParse(bad).success, JSON.stringify(bad)).toBe(false);
      for (const r of replies()) {
        expect(SuggestReply.safeParse({ ...r, context: bad }).success).toBe(false);
      }
    }
  });

  it('accepts tokens above the limit and fields it does not know', () => {
    expect(AgentContext.safeParse({ tokens: 70000, limit: 65536 }).success).toBe(true);
    expect(AgentContext.safeParse({ tokens: 0, limit: 1, model: 'x' }).success).toBe(true);
  });
});

describe('agent chat history (sections 4.1 conversationId, 4.6, 4.7)', () => {
  const replies = () => examples.filter((e) => 'kind' in e);
  const listExample = () => find((e) => 'conversations' in e);
  const conversationExample = () => find((e) => 'messages' in e && 'title' in e);
  const at = '2026-12-05T02:13:40.101Z';

  it('both 200 examples of 4.1 carry a conversationId and keep it', () => {
    for (const r of replies()) {
      expect(typeof r.conversationId).toBe('string');
      expect(SuggestReply.parse(r).conversationId).toBe(r.conversationId);
    }
  });

  it('conversationId: null stays null; without it (an older api) it is null', () => {
    for (const r of replies()) {
      expect(SuggestReply.parse({ ...r, conversationId: null }).conversationId).toBeNull();
      const older = Object.fromEntries(Object.entries(r).filter(([k]) => k !== 'conversationId'));
      expect(SuggestReply.parse(older).conversationId).toBeNull();
    }
  });

  it('rejects a conversationId that is not a hyphenated uuid', () => {
    for (const bad of [
      '5b1f8f0e2c6a4d7e9a430f6c2d1e8b77',
      '{5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77}',
      'nope',
      42,
    ]) {
      for (const r of replies()) {
        expect(SuggestReply.safeParse({ ...r, conversationId: bad }).success).toBe(false);
      }
    }
  });

  it('the 4.6 and 4.7 examples parse', () => {
    const list = ConversationList.safeParse(listExample());
    expect(list.success, JSON.stringify(list.error?.issues)).toBe(true);
    const conversation = Conversation.safeParse(conversationExample());
    expect(conversation.success, JSON.stringify(conversation.error?.issues)).toBe(true);
    expect(conversation.data?.messages.map((m) => m.kind)).toEqual(['text', 'question', 'answers']);
  });

  it('reads each payload by its kind', () => {
    const schedule = scheduleExample();
    const candidates = find((e) => e.kind === 'candidates');
    const good = [
      { role: 'user', kind: 'text', text: 'Mai đi', payload: null, createdAt: at },
      {
        role: 'user',
        kind: 'answers',
        text: 'Q?: A',
        payload: [{ question: 'Q?', answer: 'A' }],
        createdAt: at,
      },
      {
        role: 'assistant',
        kind: 'candidates',
        text: 'x',
        payload: {
          request: candidates.request,
          candidates: candidates.candidates,
          warnings: [],
        },
        createdAt: at,
      },
      { role: 'assistant', kind: 'schedule', text: 'x', payload: schedule, createdAt: at },
    ];
    for (const m of good) {
      const parsed = StoredMessage.safeParse(m);
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    }
    const bad = [
      { ...good[0], payload: {} },
      { ...good[0], role: 'assistant' },
      { ...good[1], payload: [] },
      { ...good[1], payload: { question: 'Q?', answer: 'A' } },
      { ...good[2], payload: { ...good[2]!.payload, candidates: [] } },
      { ...good[3], payload: { ...schedule, complete: false } },
      { ...good[0], text: '' },
    ];
    for (const m of bad) {
      expect(StoredMessage.safeParse(m).success, JSON.stringify(m)).toBe(false);
    }
  });

  it('leaves out a message of a kind it does not know, but not a known kind with a bad payload', () => {
    const base = conversationExample() as { messages: unknown[] };
    const withNew = {
      ...base,
      messages: [
        ...base.messages,
        { role: 'assistant', kind: 'weather', text: 'Mưa', payload: { rain: 1 }, createdAt: at },
      ],
    };
    expect(Conversation.parse(withNew).messages).toHaveLength(base.messages.length);
    const broken = {
      ...base,
      messages: [
        ...base.messages,
        { role: 'assistant', kind: 'question', text: 'x', payload: null, createdAt: at },
      ],
    };
    expect(Conversation.safeParse(broken).success).toBe(false);
  });

  it('the list holds at most 50 and every id is a uuid', () => {
    const one = (listExample() as { conversations: unknown[] }).conversations[0];
    expect(
      ConversationList.safeParse({ conversations: Array.from({ length: 51 }, () => one) }).success,
    ).toBe(false);
    expect(
      ConversationList.safeParse({ conversations: [{ ...(one as object), id: 'x' }] }).success,
    ).toBe(false);
  });
});
