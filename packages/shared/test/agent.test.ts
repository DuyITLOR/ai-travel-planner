import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  AGENT_PROBLEMS,
  AGENT_REPAIR_ROUNDS_MAX,
  AGENT_TOOL_CALLS_MAX,
  AgentContext,
  AgentSelection,
  AgentMessageRow,
  AgentQuestion,
  AgentViolation,
  Candidate,
  RuleWarning,
  Conversation,
  ConversationList,
  ScheduleReply,
  StoredMessage,
  SuggestAccepted,
  TripRequest,
  rowToStoredMessage,
} from '../src';

const contract = readFileSync(
  fileURLToPath(new URL('../../../docs/contract/agent.md', import.meta.url)),
  'utf8',
);

// `\r?`: a Windows checkout may have CRLF line endings.
const examplesIn = (text: string): Record<string, unknown>[] =>
  [...text.matchAll(/```json\r?\n([\s\S]*?)```/g)].map((m) => JSON.parse(m[1]!));
const examples = examplesIn(contract);
/** The examples of section 4.1 only: 4.2 has an abridged `schedule` message of its own. */
const section41 = examplesIn(
  contract.slice(contract.indexOf('### 4.1'), contract.indexOf('### 4.2')),
);
const find = (pred: (e: Record<string, unknown>) => boolean) => {
  const found = examples.find(pred);
  if (!found) throw new Error('example not found in docs/contract/agent.md');
  return found;
};

const scheduleExample = () => find((e) => 'stops' in e && 'complete' in e);
/** The agent messages of 4.1, shaped like 4.7 (not the snake_case Realtime row of 4.8). */
const isReply = (e: Record<string, unknown>) =>
  e.role === 'assistant' && 'kind' in e && !('conversation_id' in e);

describe('agent contract (docs/contract/agent.md)', () => {
  it('every json example of the contract parses', () => {
    expect(examples.length).toBeGreaterThanOrEqual(8);
  });

  // The limits cap `toolCalls` and `repairRounds`: one lower than the contract would make
  // every stored message over it fail to parse, and the whole conversation with it.
  it('the limits of the schemas are those of section 4.4', () => {
    const limits = contract.slice(contract.indexOf('### 4.4'), contract.indexOf('### 4.5'));
    expect(limits).toContain(`**${AGENT_TOOL_CALLS_MAX} lần gọi tool**`);
    expect(limits).toContain(`**${AGENT_REPAIR_ROUNDS_MAX} vòng**`);
  });

  it('the section 3 examples parse with their schemas', () => {
    expect(TripRequest.safeParse(find((e) => 'budgetPerPersonVnd' in e)).success).toBe(true);
    expect(Candidate.safeParse(find((e) => 'score' in e && !('kind' in e))).success).toBe(true);
    const schedule = ScheduleReply.safeParse(scheduleExample());
    expect(schedule.success, JSON.stringify(schedule.error?.issues)).toBe(true);
    expect(AgentViolation.safeParse(find((e) => 'rule' in e)).success).toBe(true);
  });

  it('the three agent messages of section 4.1 parse as StoredMessage, id and contextTokens kept', () => {
    const replies = section41.filter(isReply);
    expect(replies.map((r) => r.kind)).toEqual(['question', 'candidates', 'error']);
    for (const r of replies) {
      const parsed = StoredMessage.safeParse(r);
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
      // A question without `limitReached` reads it as false (4.1, changed on 14 Dec 2026).
      const read =
        r.kind === 'question'
          ? { ...r, payload: { ...(r.payload as object), limitReached: false } }
          : r;
      expect(parsed.data).toEqual(read);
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

  it('limitReached is a boolean, read as false on a message stored before it existed', () => {
    const example = scheduleExample();
    expect(example.limitReached).toBe(false);
    const hit = ScheduleReply.parse({ ...example, limitReached: true });
    expect(hit.limitReached).toBe(true);
    const older = Object.fromEntries(Object.entries(example).filter(([k]) => k !== 'limitReached'));
    expect(Object.keys(older)).not.toContain('limitReached');
    expect(ScheduleReply.parse(older).limitReached).toBe(false);
    expect(ScheduleReply.safeParse({ ...example, limitReached: 'yes' }).success).toBe(false);
  });

  it('ignores fields it does not know', () => {
    const reply = { ...scheduleExample(), weather: { rain: 0.1 } };
    expect(ScheduleReply.safeParse(reply).success).toBe(true);
  });

  it('ruleWarnings holds RuleWarnings, read as [] on a message stored before it existed', () => {
    const example = scheduleExample();
    const parsed = ScheduleReply.parse(example);
    // The example: no forecast, so the outdoor p091 is a warning and the plan is still complete.
    expect(parsed.complete).toBe(true);
    expect(parsed.ruleWarnings).toEqual([
      expect.objectContaining({ rule: 'rain-unchecked', placeId: 'p091' }),
    ]);
    const older = Object.fromEntries(Object.entries(example).filter(([k]) => k !== 'ruleWarnings'));
    expect(ScheduleReply.parse(older).ruleWarnings).toEqual([]);
    expect(ScheduleReply.safeParse({ ...example, ruleWarnings: ['mưa'] }).success).toBe(false);
  });

  it('the RuleWarning example parses; a code it does not know too, placeId absent but not null', () => {
    const doc = contract.slice(
      contract.indexOf('### RuleWarning'),
      contract.indexOf('### Question'),
    );
    const [example] = examplesIn(doc);
    expect(RuleWarning.parse(example)).toEqual(example);
    expect(RuleWarning.safeParse({ rule: 'heat-unchecked', message: 'Chưa có.' }).success).toBe(
      true,
    );
    expect(RuleWarning.safeParse({ ...example, placeId: null }).success).toBe(false);
  });
});

describe('agent questions (section 3 Question, 4.1 questions)', () => {
  const questionExample = () => find((e) => 'options' in e && !('kind' in e));
  const replyExample = () => find((e) => e.kind === 'question');

  it('the Question block and the question example of the contract parse', () => {
    const question = AgentQuestion.safeParse(questionExample());
    expect(question.success, JSON.stringify(question.error?.issues)).toBe(true);
    const reply = StoredMessage.safeParse(replyExample());
    expect(reply.success, JSON.stringify(reply.error?.issues)).toBe(true);
    expect(reply.data?.kind === 'question' && reply.data.payload.questions.length).toBeGreaterThan(
      0,
    );
  });

  it('rejects five questions, an option of 41 characters and seven options', () => {
    const q = questionExample();
    const reply = { ...replyExample() };
    const asking = (questions: unknown[]) => ({ ...reply, payload: { questions } });
    expect(StoredMessage.safeParse(asking([q, q, q, q])).success).toBe(true);
    expect(StoredMessage.safeParse(asking([q, q, q, q, q])).success).toBe(false);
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
});

describe('agent context (section 4.1 contextTokens and contextLimit)', () => {
  const replies = () => section41.filter(isReply);

  it('the question and candidates examples carry contextTokens; the error none', () => {
    for (const r of replies()) {
      const parsed = StoredMessage.parse(r);
      if (parsed.kind === 'error') expect(parsed.contextTokens).toBeNull();
      else expect(parsed.contextTokens).toBeGreaterThan(0);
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
    }
    for (const bad of [-1, 1.5, '3120', Number.MAX_SAFE_INTEGER + 2]) {
      for (const r of replies()) {
        expect(StoredMessage.safeParse({ ...r, contextTokens: bad }).success).toBe(false);
      }
    }
  });

  it('accepts tokens above the limit and fields it does not know', () => {
    expect(AgentContext.safeParse({ tokens: 70000, limit: 65536 }).success).toBe(true);
    expect(AgentContext.safeParse({ tokens: 0, limit: 1, model: 'x' }).success).toBe(true);
  });
});

describe('agent chat history (sections 4.1 conversationId, 4.6, 4.7)', () => {
  const listExample = () => find((e) => 'conversations' in e);
  const conversationExample = () => find((e) => 'messages' in e && 'title' in e);
  const at = '2026-12-05T02:13:40.101Z';

  it('the 202 of 4.1 rejects a conversationId that is not a hyphenated uuid', () => {
    const accepted = find((e) => 'messageId' in e);
    expect(SuggestAccepted.parse(accepted).conversationId).toBe(accepted.conversationId);
    for (const bad of [
      '5b1f8f0e2c6a4d7e9a430f6c2d1e8b77',
      '{5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77}',
      'nope',
      42,
      null,
    ]) {
      expect(SuggestAccepted.safeParse({ ...accepted, conversationId: bad }).success).toBe(false);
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
    const candidates = find((e) => e.kind === 'candidates').payload as Record<string, unknown>;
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
    // Section 4.7: an offer made for a group carries its `tripId`, a uuid.
    const forGroup = {
      ...good[2]!,
      payload: { ...good[2]!.payload, tripId: '7d6c5b4a-3e2f-4a1b-9c8d-7e6f5a4b3c2d' },
    };
    expect(StoredMessage.safeParse(forGroup).success).toBe(true);
    // Section 4.1: a place the server added carries `addedByServer: true`, never `false`.
    const list = candidates.candidates as Record<string, unknown>[];
    const added = { ...list[0], score: 0, addedByServer: true };
    const withAdded = { ...good[2]!, payload: { ...good[2]!.payload, candidates: [added] } };
    expect(StoredMessage.safeParse(withAdded).success).toBe(true);
    const bad = [
      { ...forGroup, payload: { ...forGroup.payload, tripId: 'nhóm 1' } },
      {
        ...withAdded,
        payload: { ...withAdded.payload, candidates: [{ ...added, addedByServer: false }] },
      },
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

  it('a candidates payload says what the turn used of the plan, read as false, 0, 0 when older', () => {
    const candidates = find((e) => e.kind === 'candidates').payload as Record<string, unknown>;
    const offer = (payload: Record<string, unknown>) =>
      StoredMessage.safeParse({
        role: 'assistant',
        kind: 'candidates',
        text: 'x',
        payload,
        createdAt: at,
      });
    const example = offer(candidates);
    expect(example.success, JSON.stringify(example.error?.issues)).toBe(true);
    if (example.data?.kind !== 'candidates') throw new Error('a candidates message');
    expect(example.data.payload.limitReached).toBe(false);
    expect(example.data.payload.toolCalls).toBe(4);
    expect(example.data.payload.seconds).toBe(11.274);

    const hit = offer({ ...candidates, limitReached: true, toolCalls: 12, seconds: 90 });
    if (hit.data?.kind !== 'candidates') throw new Error('a candidates message');
    expect(hit.data.payload.limitReached).toBe(true);

    const older = Object.fromEntries(
      Object.entries(candidates).filter(
        ([k]) => !['limitReached', 'toolCalls', 'seconds'].includes(k),
      ),
    );
    const read = offer(older);
    if (read.data?.kind !== 'candidates') throw new Error('a candidates message');
    expect(read.data.payload.limitReached).toBe(false);
    expect(read.data.payload.toolCalls).toBe(0);
    expect(read.data.payload.seconds).toBe(0);

    for (const bad of [
      { limitReached: 'yes' },
      { toolCalls: 13 },
      { toolCalls: 1.5 },
      { toolCalls: -1 },
      { seconds: -1 },
      { seconds: '12' },
    ]) {
      expect(offer({ ...candidates, ...bad }).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('question and schedule payloads say what the turn used of the plan, read as 0, 0 when older', () => {
    const question = find((e) => e.kind === 'question').payload as Record<string, unknown>;
    const schedule = scheduleExample();
    const message = (kind: 'question' | 'schedule', payload: Record<string, unknown>) =>
      StoredMessage.safeParse({ role: 'assistant', kind, text: 'x', payload, createdAt: at });
    const usage = (parsed: ReturnType<typeof message>) => {
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
      const d = parsed.data;
      if (d?.kind !== 'question' && d?.kind !== 'schedule') throw new Error('an agent reply');
      return [d.payload.toolCalls, d.payload.seconds];
    };
    expect(usage(message('question', question))).toEqual([0, 2.481]);
    expect(usage(message('schedule', schedule))).toEqual([3, 4.218]);

    const without = (p: Record<string, unknown>) =>
      Object.fromEntries(Object.entries(p).filter(([k]) => !['toolCalls', 'seconds'].includes(k)));
    expect(usage(message('question', without(question)))).toEqual([0, 0]);
    expect(usage(message('schedule', without(schedule)))).toEqual([0, 0]);
    expect(ScheduleReply.parse(without(schedule)).toolCalls).toBe(0);

    for (const bad of [{ toolCalls: 13 }, { toolCalls: 1.5 }, { seconds: -1 }, { seconds: '2' }]) {
      expect(message('question', { ...question, ...bad }).success, JSON.stringify(bad)).toBe(false);
      expect(message('schedule', { ...schedule, ...bad }).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('schedule and error payloads carry the run log, read as 0 and [] when older (3, 4.7)', () => {
    const schedule = scheduleExample();
    const error = { type: 'agent-failed', status: 502, toolCalls: 3, seconds: 41.207 };
    const message = (kind: 'schedule' | 'error', payload: Record<string, unknown>) =>
      StoredMessage.safeParse({ role: 'assistant', kind, text: 'x', payload, createdAt: at });
    const log = (parsed: ReturnType<typeof message>) => {
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
      const d = parsed.data;
      if (d?.kind !== 'schedule' && d?.kind !== 'error') throw new Error('a schedule or an error');
      return [d.payload.repairRounds, d.payload.violationsBlocked];
    };
    const older = (p: Record<string, unknown>) =>
      Object.fromEntries(
        Object.entries(p).filter(([k]) => !['repairRounds', 'violationsBlocked'].includes(k)),
      );
    expect(Object.keys(older(schedule))).not.toContain('repairRounds');
    expect(log(message('schedule', older(schedule)))).toEqual([0, []]);
    expect(log(message('error', error))).toEqual([0, []]);

    const repaired = {
      repairRounds: 2,
      violationsBlocked: ['outside-opening-hours', 'a-rule-not-known-yet', 'outside-opening-hours'],
    };
    expect(log(message('schedule', { ...schedule, ...repaired }))).toEqual([
      2,
      repaired.violationsBlocked,
    ]);
    expect(log(message('error', { ...error, ...repaired }))).toEqual([
      2,
      repaired.violationsBlocked,
    ]);

    for (const bad of [
      { repairRounds: 3 },
      { repairRounds: 1.5 },
      { repairRounds: -1 },
      { violationsBlocked: 'outside-opening-hours' },
      { violationsBlocked: [1] },
    ]) {
      expect(message('schedule', { ...schedule, ...bad }).success, JSON.stringify(bad)).toBe(false);
      expect(message('error', { ...error, ...bad }).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('a question that ends its plan says limitReached; any other reads as false (4.1, 4.4)', () => {
    const question = find((e) => e.kind === 'question').payload as Record<string, unknown>;
    const message = (payload: Record<string, unknown>) =>
      StoredMessage.safeParse({
        role: 'assistant',
        kind: 'question',
        text: 'x',
        payload,
        createdAt: at,
      });
    const limit = (parsed: ReturnType<typeof message>) => {
      expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
      if (parsed.data?.kind !== 'question') throw new Error('a question message');
      return parsed.data.payload.limitReached;
    };
    expect(limit(message(question))).toBe(false);
    expect(limit(message({ ...question, limitReached: true }))).toBe(true);
    for (const bad of [{ limitReached: 'yes' }, { limitReached: 1 }]) {
      expect(message({ ...question, ...bad }).success, JSON.stringify(bad)).toBe(false);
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

describe('agent suggest (4.1 202, 4.7 id and contextTokens, 4.8 Realtime)', () => {
  const ID = '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77';
  const at = '2026-12-07T07:45:00.123Z';
  const acceptedExample = () => find((e) => 'messageId' in e);
  const rowExample = () => find((e) => 'conversation_id' in e);

  it('the 202 example of 4.1 parses', () => {
    const parsed = SuggestAccepted.safeParse(acceptedExample());
    expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    expect(parsed.data).toEqual(acceptedExample());
  });

  it('rejects a 202 without a conversation, with a bad message id or a limit below 1', () => {
    const ok = { conversationId: ID, messageId: 1042, contextLimit: 65536 };
    expect(SuggestAccepted.safeParse({ ...ok, extra: 1 }).success).toBe(true);
    for (const bad of [
      { ...ok, conversationId: null },
      { ...ok, conversationId: 'nope' },
      { ...ok, messageId: 0 },
      { ...ok, messageId: 1.5 },
      { ...ok, messageId: '1042' },
      { ...ok, messageId: Number.MAX_SAFE_INTEGER + 2 },
      { ...ok, contextLimit: 0 },
      { conversationId: ID, messageId: 1 },
    ]) {
      expect(SuggestAccepted.safeParse(bad).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('a stored message carries id and contextTokens; an error message its type and status', () => {
    const reply = StoredMessage.parse({
      id: 1043,
      role: 'assistant',
      kind: 'question',
      text: 'Mấy người?',
      payload: { questions: [] },
      contextTokens: 3120,
      createdAt: at,
    });
    expect(reply).toMatchObject({ id: 1043, contextTokens: 3120 });
    const error = StoredMessage.parse({
      id: 1044,
      role: 'assistant',
      kind: 'error',
      text: 'Agent chưa trả lời được, bạn thử lại nhé.',
      payload: { type: 'agent-failed', status: 502 },
      contextTokens: null,
      createdAt: at,
    });
    // An error stored before 14 Dec 2026 has no usage: read as 0, 0 (4.1, 4.7), and none
    // stored before 22 Dec 2026 has a repair log: read as 0, [].
    expect(error.kind === 'error' && error.payload).toEqual({
      type: 'agent-failed',
      status: 502,
      toolCalls: 0,
      seconds: 0,
      repairRounds: 0,
      violationsBlocked: [],
    });
    const used = StoredMessage.parse({
      ...error,
      payload: { type: 'agent-failed', status: 502, toolCalls: 3, seconds: 41.2 },
    });
    expect(used.kind === 'error' && [used.payload.toolCalls, used.payload.seconds]).toEqual([
      3, 41.2,
    ]);
    for (const bad of [
      { ...error, role: 'user' },
      { ...error, payload: null },
      { ...error, payload: { type: 'agent-failed' } },
      { ...error, payload: { type: '', status: 502 } },
      { ...error, payload: { type: 'agent-failed', status: 502, toolCalls: 13 } },
      { ...error, payload: { type: 'agent-failed', status: 502, toolCalls: 1.5 } },
      { ...error, payload: { type: 'agent-failed', status: 502, seconds: -1 } },
      { ...error, id: 0 },
      { ...error, id: 2.5 },
      { ...reply, contextTokens: -1 },
      { ...reply, contextTokens: 1.5 },
    ]) {
      expect(StoredMessage.safeParse(bad).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('the Realtime row of 4.8 becomes the 4.7 message it is', () => {
    const row = rowExample();
    const parsed = AgentMessageRow.safeParse(row);
    expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    expect(rowToStoredMessage(row)).toEqual({
      id: 1043,
      role: 'assistant',
      kind: 'question',
      text: 'Bạn đi mấy giờ?',
      // The 4.8 row holds no toolCalls, seconds or limitReached: read as 0, 0 and false (4.1,
      // changed on 14 Dec 2026).
      payload: { questions: [], toolCalls: 0, seconds: 0, limitReached: false },
      contextTokens: 3120,
      createdAt: '2026-12-07T07:45:00.123456+00:00',
    });
  });

  it('accepts a Postgres timestamp with microseconds and an offset, and columns it does not know', () => {
    for (const createdAt of [
      '2026-12-07T07:45:00.123456+00:00',
      '2026-12-07T14:45:00+07:00',
      '2026-12-07T07:45:00Z',
    ]) {
      const ok = { ...rowExample(), created_at: createdAt, extra: true };
      expect(rowToStoredMessage(ok)?.createdAt, createdAt).toBe(createdAt);
    }
  });

  it('leaves out a row it cannot read instead of throwing', () => {
    const row = rowExample();
    for (const bad of [
      null,
      'x',
      { ...row, id: '1043' },
      { ...row, id: 1.5 },
      { ...row, id: 0 },
      { ...row, conversation_id: 'nope' },
      { ...row, kind: 'weather' },
      { ...row, role: 'system' },
      { ...row, payload: null },
      { ...row, context_tokens: -3 },
      { ...row, created_at: 'yesterday' },
      { ...row, text: '' },
    ]) {
      expect(() => rowToStoredMessage(bad)).not.toThrow();
      expect(rowToStoredMessage(bad), JSON.stringify(bad)).toBeNull();
    }
  });
});

describe('agent schedule (4.2 202, 4.7 selection)', () => {
  const selectionExample = () => find((e) => e.kind === 'selection');
  const scheduleMessage = () => find((e) => e.kind === 'schedule');

  it('the selection example of 4.7 parses as StoredMessage, kept as it is', () => {
    const parsed = StoredMessage.safeParse(selectionExample());
    expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    expect(parsed.data).toEqual(selectionExample());
  });

  it('the schedule message of 4.2 is an assistant message with the ScheduleReply example', () => {
    const m = scheduleMessage();
    expect(m.role).toBe('assistant');
    expect(m.contextTokens).toBeNull();
    const full = StoredMessage.safeParse({ ...m, payload: scheduleExample() });
    expect(full.success, JSON.stringify(full.error?.issues)).toBe(true);
  });

  it('a selection is a user message with three lists; pinned among kept, dropped outside', () => {
    const example = selectionExample();
    const payload = example.payload as AgentSelection;
    for (const bad of [
      { ...example, role: 'assistant' },
      { ...example, payload: null },
      { ...example, payload: { ...payload, pinnedIds: undefined } },
      { ...example, payload: { ...payload, droppedIds: undefined } },
      { ...example, payload: { ...payload, placeIds: [] } },
      { ...example, payload: { ...payload, pinnedIds: ['p047'] } },
      { ...example, payload: { ...payload, droppedIds: ['p001'] } },
      { ...example, payload: { ...payload, droppedIds: ['P047'] } },
      { ...example, text: '' },
    ]) {
      expect(StoredMessage.safeParse(bad).success, JSON.stringify(bad)).toBe(false);
    }
    expect(
      AgentSelection.safeParse({ placeIds: ['p001'], pinnedIds: [], droppedIds: [] }).success,
    ).toBe(true);
    const thirteen = Array.from({ length: 13 }, (_, i) => `p${String(100 + i)}`);
    expect(
      AgentSelection.safeParse({ placeIds: ['p001'], pinnedIds: [], droppedIds: thirteen }).success,
    ).toBe(false);
  });

  it('a conversation ending in a selection keeps it', () => {
    const conversation = Conversation.parse({
      id: '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77',
      title: 'Mai đi',
      messages: [selectionExample()],
    });
    expect(conversation.messages.map((m) => m.kind)).toEqual(['selection']);
  });
});
