import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ScheduleReply } from './agent';

const contract = readFileSync(new URL('../../../docs/contract/agent.md', import.meta.url), 'utf8');

/** Ví dụ ScheduleReply của mục 3: khối ```json có `stops` và `complete`. */
function scheduleExample(): Record<string, unknown> {
  const blocks = [...contract.matchAll(/```json\n([\s\S]*?)\n```/g)].map(
    (m) => JSON.parse(m[1] ?? 'null') as unknown,
  );
  const example = blocks.find(
    (b): b is Record<string, unknown> =>
      typeof b === 'object' && b !== null && 'stops' in b && 'complete' in b,
  );
  expect(example, 'mục 3 có ví dụ ScheduleReply').toBeDefined();
  return example ?? {};
}

/** Các mã gợi ý của bảng "Ngày đi hợp lý" (mục 4.5), theo thứ tự các dòng. */
function adviceCodes(): string[] {
  const from = contract.indexOf('**Ngày đi hợp lý (gợi ý, không chặn).**');
  const until = contract.indexOf('### 4.6');
  expect(from, 'mục 4.5 có "Ngày đi hợp lý"').toBeGreaterThanOrEqual(0);
  return contract
    .slice(from, until)
    .split('\n')
    .flatMap((line) => /^\| `([a-z-]+)`/.exec(line)?.[1] ?? []);
}

describe('ScheduleReply.advice (docs/contract/agent.md mục 3, 4.5 "Ngày đi hợp lý")', () => {
  it('ví dụ của contract đọc được, giữ nguyên các gợi ý và vẫn complete', () => {
    const example = scheduleExample();
    const reply = ScheduleReply.parse(example);
    expect(reply.advice).toEqual(example.advice);
    expect(reply.advice.length).toBeGreaterThan(0);
    // Gợi ý không phải vi phạm: lịch của ví dụ vẫn đạt mọi luật.
    expect(reply.complete).toBe(true);
    expect(reply.violations).toEqual([]);
    // Mã trong ví dụ đều là mã của bảng 4.5.
    const codes = adviceCodes();
    expect(codes).toEqual([
      'meal-missing',
      'eating-in-a-row',
      'idle-gap',
      'long-stay',
      'route-detour',
      'budget-underused',
    ]);
    for (const a of reply.advice) expect(codes).toContain(a.rule);
  });

  it('tin lưu trước 30 Dec 2026 không có advice: đọc là []', () => {
    const stored = scheduleExample();
    delete stored.advice;
    expect(ScheduleReply.parse(stored).advice).toEqual([]);
  });

  it('mã gợi ý là tập mở: mã lạ vẫn đọc được, placeId vắng chứ không null', () => {
    const reply = ScheduleReply.parse({
      ...scheduleExample(),
      advice: [{ rule: 'too-many-museums', message: 'Lịch có nhiều bảo tàng liền nhau.' }],
    });
    expect(reply.advice).toEqual([
      { rule: 'too-many-museums', message: 'Lịch có nhiều bảo tàng liền nhau.' },
    ]);
    expect(
      ScheduleReply.safeParse({
        ...scheduleExample(),
        advice: [{ rule: 'idle-gap', message: 'x', placeId: null }],
      }).success,
    ).toBe(false);
  });
});
