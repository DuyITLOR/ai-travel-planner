import { describe, expect, it } from 'vitest';
import { ApiProblem } from '@/lib/api';
import { describeFailure } from './failure';

describe('describeFailure', () => {
  it('asks to wait for the running turn on 409 turn-in-progress (agent.md 2, 4.3)', () => {
    const failure = describeFailure(new ApiProblem(409, 'turn-in-progress', [], 'A turn runs.'));
    expect(failure.signIn).toBe(false);
    expect(failure.text).toBe(
      'Agent vẫn đang trả lời tin trước của cuộc này. Đợi tin đó tới rồi thử lại nhé.',
    );
  });
});
