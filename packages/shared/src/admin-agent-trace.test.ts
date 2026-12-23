import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  AdminAgentConversation,
  AdminAgentConversationDetail,
  AdminAgentConversations,
  AgentRun,
  AgentRunStep,
} from './admin';

const admin = readFileSync(new URL('../../../docs/contract/admin.md', import.meta.url), 'utf8');

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(heading: string): unknown {
  const from = admin.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(admin.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? 'null');
}

const summary = exampleAfter('### 5.11');
const run = exampleAfter('### 5.12');

const message = {
  id: 1043,
  role: 'assistant',
  kind: 'schedule',
  text: 'Lịch 2 điểm, mỗi người khoảng 120.000 đ.',
  payload: { stops: [] },
  contextTokens: null,
  createdAt: '2026-12-23T03:16:10.456789Z',
};

describe('5.11 AgentConversationSummary', () => {
  it('parses the contract example', () => {
    const parsed = AdminAgentConversation.parse(summary);
    expect(parsed.runCount).toBe(2);
    expect(AdminAgentConversations.parse({ conversations: [summary] }).conversations).toHaveLength(
      1,
    );
  });

  it('accepts an outcome it does not know and a missing owner name', () => {
    const parsed = AdminAgentConversation.parse({
      ...(summary as object),
      ownerName: null,
      lastOutcome: 'something-new',
    });
    expect(parsed.lastOutcome).toBe('something-new');
  });

  it('rejects a negative or fractional count', () => {
    expect(
      AdminAgentConversation.safeParse({ ...(summary as object), messageCount: -1 }).success,
    ).toBe(false);
    expect(
      AdminAgentConversation.safeParse({ ...(summary as object), runCount: 1.5 }).success,
    ).toBe(false);
  });
});

describe('5.12 AgentRun', () => {
  it('parses the contract example with its steps in order', () => {
    const parsed = AgentRun.parse(run);
    expect(parsed.steps.map((s) => s.kind)).toEqual(['tool', 'model', 'validator', 'repair']);
    expect(parsed.model).toBe('gemini-3.5-flash-lite');
  });

  it('parses a whole conversation with a run whose message was not saved', () => {
    // 5.12 is the summary of 5.11 without its three counts.
    const head = Object.fromEntries(
      Object.entries(summary as Record<string, unknown>).filter(
        ([key]) => !['messageCount', 'runCount', 'lastOutcome'].includes(key),
      ),
    );
    const parsed = AdminAgentConversationDetail.parse({
      ...head,
      messages: [message],
      runs: [{ ...(run as object), messageId: null, model: null }],
    });
    expect(parsed.runs[0]?.messageId).toBeNull();
    expect(parsed.messages[0]?.kind).toBe('schedule');
  });

  it('rejects a negative duration and a fractional token count', () => {
    const step = { seq: 0, kind: 'tool', name: 'get_menu', startMs: 0, ok: true, detail: {} };
    expect(AgentRunStep.safeParse({ ...step, durationMs: -1 }).success).toBe(false);
    expect(AgentRunStep.safeParse({ ...step, durationMs: 3 }).success).toBe(true);
    expect(AgentRun.safeParse({ ...(run as object), promptTokens: 12.5 }).success).toBe(false);
  });

  it('accepts a step kind it does not know, and refuses a detail that is not an object', () => {
    const step = {
      seq: 0,
      kind: 'future-kind',
      name: 'x',
      startMs: 0,
      durationMs: 0,
      ok: true,
      detail: {},
    };
    expect(AgentRunStep.safeParse(step).success).toBe(true);
    expect(AgentRunStep.safeParse({ ...step, detail: [] }).success).toBe(false);
  });

  it('refuses a turn other than suggest or schedule', () => {
    expect(AgentRun.safeParse({ ...(run as object), turn: 'chat' }).success).toBe(false);
  });
});
