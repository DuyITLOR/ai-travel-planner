import { StoredMessage } from '@atp/shared';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Supabase giả: test không mở kết nối Realtime nào.
type Handler = (change: { new: unknown }) => void;
const calls: string[] = [];
let handler: Handler | null = null;
let filter: Record<string, string> | null = null;
let statusCallback: ((status: string) => void) | null = null;
const channel = {
  on: (_kind: string, f: Record<string, string>, h: Handler) => {
    calls.push('on');
    filter = f;
    handler = h;
    return channel;
  },
  subscribe: (cb: (status: string) => void) => {
    calls.push('subscribe');
    statusCallback = cb;
    return channel;
  },
};
const client = {
  auth: { getSession: async () => ({ data: { session: { access_token: 'tok' } } }) },
  realtime: {
    setAuth: async (token: string | null) => {
      calls.push(`setAuth:${token}`);
    },
  },
  channel: (name: string) => {
    calls.push(`channel:${name}`);
    return channel;
  },
  removeChannel: async () => {
    calls.push('removeChannel');
  },
};
vi.mock('@/lib/supabase/client', () => ({ supabaseBrowser: () => client }));

const { POLL_INTERVAL_MS, REPLY_TIMEOUT_MS, pollReply, replyFor, watchConversation } =
  await import('./realtime');

const ID = '5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77';
const at = '2026-12-07T07:45:00.123Z';

const msg = (m: Record<string, unknown>) => StoredMessage.parse({ createdAt: at, ...m });
const user = (id: number) => msg({ id, role: 'user', kind: 'text', text: 'Mai đi', payload: null });
const asks = (id: number) =>
  msg({ id, role: 'assistant', kind: 'question', text: 'Mấy người?', payload: { questions: [] } });
const fails = (id: number) =>
  msg({
    id,
    role: 'assistant',
    kind: 'error',
    text: 'Agent chưa trả lời được, bạn thử lại nhé.',
    payload: { type: 'agent-failed', status: 502 },
  });

const row = {
  id: 1043,
  conversation_id: ID,
  role: 'assistant',
  kind: 'question',
  text: 'Bạn đi mấy giờ?',
  payload: { questions: [] },
  context_tokens: 3120,
  created_at: '2026-12-07T07:45:00.123456+00:00',
};

/** Lets the pending promises of `watchConversation` (session, setAuth) run. */
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  calls.length = 0;
  handler = null;
  filter = null;
  statusCallback = null;
});

describe('replyFor (section 4.1: the message that ends the turn)', () => {
  it('skips user messages and messages up to afterId', () => {
    expect(replyFor([user(10), asks(9), user(11)], 10)).toBeNull();
    expect(replyFor([asks(10)], 10)).toBeNull();
    expect(replyFor([user(10), asks(12), user(13)], 10)?.id).toBe(12);
  });

  it('takes the first agent message after afterId, whatever order they come in', () => {
    expect(replyFor([asks(15), fails(12)], 10)?.id).toBe(12);
  });

  it('takes an error message as the reply', () => {
    expect(replyFor([user(10), fails(11)], 10)).toMatchObject({
      kind: 'error',
      payload: { type: 'agent-failed', status: 502 },
    });
  });

  it('never takes a message without an id (an older api)', () => {
    const older = msg({
      role: 'assistant',
      kind: 'question',
      text: 'x',
      payload: { questions: [] },
    });
    expect(replyFor([older], 0)).toBeNull();
  });

  it('waits longer than the server turn limit of 120 s', () => {
    expect(REPLY_TIMEOUT_MS).toBe(130_000);
  });
});

describe('watchConversation (section 4.8)', () => {
  it('sets the token, then subscribes to INSERTs of this conversation only', async () => {
    watchConversation(ID, () => {});
    await settle();
    expect(calls).toEqual(['setAuth:tok', `channel:agent-messages:${ID}`, 'on', 'subscribe']);
    expect(filter).toEqual({
      event: 'INSERT',
      schema: 'public',
      table: 'agent_messages',
      filter: `conversation_id=eq.${ID}`,
    });
  });

  it('passes on rows it can read and drops the rest without throwing', async () => {
    const got: StoredMessage[] = [];
    watchConversation(ID, (m) => got.push(m));
    await settle();
    for (const bad of [
      null,
      { ...row, id: '1043' },
      { ...row, kind: 'weather' },
      { ...row, payload: null },
      { ...row, created_at: 'nope' },
    ]) {
      expect(() => handler?.({ new: bad })).not.toThrow();
    }
    handler?.({ new: row });
    expect(got).toEqual([
      {
        id: 1043,
        role: 'assistant',
        kind: 'question',
        text: 'Bạn đi mấy giờ?',
        // No toolCalls, seconds or limitReached in the row: read as 0, 0 and false (contract
        // 4.1, 14 Dec 2026).
        payload: { questions: [], toolCalls: 0, seconds: 0, limitReached: false },
        contextTokens: 3120,
        createdAt: '2026-12-07T07:45:00.123456+00:00',
      },
    ]);
  });

  it('calls onSubscribed on every SUBSCRIBED, not on other statuses', async () => {
    const onSubscribed = vi.fn();
    watchConversation(ID, () => {}, onSubscribed);
    await settle();
    statusCallback?.('CHANNEL_ERROR');
    expect(onSubscribed).not.toHaveBeenCalled();
    statusCallback?.('SUBSCRIBED');
    statusCallback?.('SUBSCRIBED');
    expect(onSubscribed).toHaveBeenCalledTimes(2);
  });

  it('the returned function removes the channel; stopped early, it never subscribes', async () => {
    const stop = watchConversation(ID, () => {});
    await settle();
    stop();
    expect(calls.at(-1)).toBe('removeChannel');

    calls.length = 0;
    watchConversation(ID, () => {})();
    await settle();
    expect(calls).not.toContain('subscribe');
  });
});

describe('pollReply (section 4.8: reread 4.7 while waiting)', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('rereads every interval until the reply, then calls onReply once and stops', async () => {
    // The first turn of a new conversation: the reply lands after the read that followed SUBSCRIBED.
    const answers = [[user(10)], [user(10)], [user(10), asks(11)]];
    const read = vi.fn(async () => answers.shift() ?? [user(10), asks(11)]);
    const onReply = vi.fn();
    pollReply(read, 10, onReply);

    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS - 1);
    expect(read).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(read).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS * 2);
    expect(read).toHaveBeenCalledTimes(3);
    expect(onReply).toHaveBeenCalledTimes(1);
    expect(onReply).toHaveBeenCalledWith(expect.objectContaining({ id: 11, kind: 'question' }));

    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS * 5);
    expect(read).toHaveBeenCalledTimes(3);
  });

  it('keeps polling after a failed read', async () => {
    const read = vi
      .fn<() => Promise<StoredMessage[]>>()
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValue([user(10), fails(11)]);
    const onReply = vi.fn();
    pollReply(read, 10, onReply);

    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS * 2);
    expect(read).toHaveBeenCalledTimes(2);
    expect(onReply).toHaveBeenCalledWith(expect.objectContaining({ kind: 'error' }));
  });

  it('does not start a read while the previous one is still running', async () => {
    let finish: (v: StoredMessage[]) => void = () => {};
    const read = vi.fn(() => new Promise<StoredMessage[]>((r) => (finish = r)));
    pollReply(read, 10, () => {});

    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS * 5);
    expect(read).toHaveBeenCalledTimes(1);
    finish([user(10)]);
    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS);
    expect(read).toHaveBeenCalledTimes(2);
  });

  it('the returned function stops it, also during a read', async () => {
    let finish: (v: StoredMessage[]) => void = () => {};
    const read = vi.fn(() => new Promise<StoredMessage[]>((r) => (finish = r)));
    const onReply = vi.fn();
    const stop = pollReply(read, 10, onReply);

    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS);
    stop();
    finish([user(10), asks(11)]);
    await vi.advanceTimersByTimeAsync(POLL_INTERVAL_MS * 3);
    expect(onReply).not.toHaveBeenCalled();
    expect(read).toHaveBeenCalledTimes(1);
  });

  it('polls well inside the 130 s wait', () => {
    expect(POLL_INTERVAL_MS).toBeLessThan(REPLY_TIMEOUT_MS / 10);
  });
});
