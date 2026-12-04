import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  AGENT_PROBLEMS,
  AgentViolation,
  Candidate,
  ScheduleReply,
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
