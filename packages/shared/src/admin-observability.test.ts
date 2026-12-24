import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { AgentAlert, AgentAlerts, AgentMetrics, AgentRun, AgentRunLogLine } from './admin';

const admin = readFileSync(new URL('../../../docs/contract/admin.md', import.meta.url), 'utf8');

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(heading: string): Record<string, unknown> {
  const from = admin.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(admin.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? '{}') as Record<string, unknown>;
}

const metrics = exampleAfter('### 5.15');
const alert = exampleAfter('### 5.16');
const run = exampleAfter('### 5.14');
const spend = metrics.spend as Record<string, unknown>;
const slo = metrics.slo as Record<string, unknown>;

const logLine = {
  time: '2026-12-23T03:16:04.120000Z',
  level: 'INFO',
  target: 'atp_api::agent::run',
  message: 'model call',
  fields: { elapsed_ms: 2810, outcome: 'text', prompt_tokens: 6020 },
};

describe('5.14 AgentRun: plan, limit and logs (agent.md 4.10)', () => {
  it('reads a run of the contract example without them as a run recorded before', () => {
    const parsed = AgentRun.parse(run);
    expect(parsed.planSeq).toBeNull();
    expect(parsed.limitHit).toBeNull();
    expect(parsed.logs).toEqual([]);
  });

  it('parses a run with its plan, an unknown limit and its log lines', () => {
    const parsed = AgentRun.parse({
      ...run,
      planSeq: 1,
      limitHit: 'something-new',
      logs: [logLine],
    });
    expect(parsed.planSeq).toBe(1);
    expect(parsed.limitHit).toBe('something-new');
    expect(parsed.logs[0]?.message).toBe('model call');
  });

  it('rejects a negative or fractional plan and a log line whose fields are not an object', () => {
    expect(AgentRun.safeParse({ ...run, planSeq: -1 }).success).toBe(false);
    expect(AgentRun.safeParse({ ...run, planSeq: 0.5 }).success).toBe(false);
    expect(AgentRunLogLine.safeParse({ ...logLine, fields: ['x'] }).success).toBe(false);
  });
});

describe('5.15 AgentMetrics', () => {
  it('parses the contract example', () => {
    const parsed = AgentMetrics.parse(metrics);
    expect(parsed.hours).toBe(24);
    expect(parsed.spend.capMicroUsd).toBe(5_000_000);
    expect(parsed.limitStops.planSpent).toBe(0);
    expect(parsed.slo.breached).toBe(false);
  });

  it('accepts null percentiles and an SLO not judged yet', () => {
    const parsed = AgentMetrics.parse({
      ...metrics,
      plans: 0,
      plansPerHour: [],
      planSeconds: { p50: null, p90: null },
      slo: { ...slo, turnsInWindow: 2, withinPercent: null },
    });
    expect(parsed.planSeconds.p50).toBeNull();
    expect(parsed.slo.withinPercent).toBeNull();
  });

  it('rejects a float, negative or unsafe micro-USD amount', () => {
    for (const bad of [0.5, 196971.4, -1, Number.MAX_SAFE_INTEGER + 2]) {
      expect(
        AgentMetrics.safeParse({ ...metrics, spend: { ...spend, windowMicroUsd: bad } }).success,
        String(bad),
      ).toBe(false);
    }
  });

  it('rejects a window outside 1 to 168 hours and a fractional count', () => {
    expect(AgentMetrics.safeParse({ ...metrics, hours: 0 }).success).toBe(false);
    expect(AgentMetrics.safeParse({ ...metrics, hours: 169 }).success).toBe(false);
    expect(AgentMetrics.safeParse({ ...metrics, turns: 1.5 }).success).toBe(false);
  });

  it('accepts an outcome and a rule it does not know', () => {
    const parsed = AgentMetrics.parse({
      ...metrics,
      outcomes: [{ outcome: 'something-new', count: 1 }],
      violationsBlocked: { total: 1, byRule: [{ rule: 'new-rule', count: 1 }] },
    });
    expect(parsed.outcomes[0]?.outcome).toBe('something-new');
  });
});

describe('5.16 AgentAlerts', () => {
  it('parses the contract example, open and resolved', () => {
    expect(AgentAlert.parse(alert).resolvedAt).toBeNull();
    const resolved = { ...alert, resolvedAt: '2026-12-23T09:00:00.000000Z', notified: false };
    expect(AgentAlerts.parse({ alerts: [alert, resolved] }).alerts).toHaveLength(2);
  });

  it('rejects a percent over 100', () => {
    expect(AgentAlert.safeParse({ ...alert, valuePercent: 101 }).success).toBe(false);
  });
});
