import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ADMIN_LOG_LEVELS, AdminLogs } from './admin';

const admin = readFileSync(new URL('../../../docs/contract/admin.md', import.meta.url), 'utf8');

/** Khối ```json đầu tiên sau tiêu đề `heading`. */
function exampleAfter(heading: string): Record<string, unknown> {
  const from = admin.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(admin.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? '{}') as Record<string, unknown>;
}

describe('admin.md 5.18: dòng log của api', () => {
  const example = exampleAfter('### 5.18');

  it('đọc được ví dụ của contract', () => {
    const parsed = AdminLogs.parse(example);
    expect(parsed.lines[0]?.message).toBe('plan session saved');
    expect(parsed.lines[0]?.runId).toBeNull();
    expect(parsed.lines[0]?.ids).toContain(parsed.id);
  });

  it('level của query đúng như contract', () => {
    const section = admin.slice(admin.indexOf('### 5.18'));
    const row = section.split('\n').find((l) => l.startsWith('| `level` |')) ?? '';
    for (const level of ADMIN_LOG_LEVELS) expect(row).toContain(`\`${level}\``);
  });

  it('từ chối id không phải UUID, hours ngoài 1–168 và dòng thiếu ids', () => {
    expect(AdminLogs.safeParse({ ...example, id: 'abc' }).success).toBe(false);
    expect(AdminLogs.safeParse({ ...example, hours: 169 }).success).toBe(false);
    expect(AdminLogs.safeParse({ ...example, hours: 1.5 }).success).toBe(false);
    const lines = example.lines as Record<string, unknown>[];
    const noIds = lines.map(({ ids: _ids, ...rest }) => rest);
    expect(AdminLogs.safeParse({ ...example, lines: noIds }).success).toBe(false);
  });

  it('chấp nhận level lạ của một dòng (chuỗi mở) và trường mới', () => {
    const lines = (example.lines as Record<string, unknown>[]).map((l) => ({
      ...l,
      level: 'NOTICE',
      extra: 1,
    }));
    expect(AdminLogs.safeParse({ ...example, lines }).success).toBe(true);
  });
});
