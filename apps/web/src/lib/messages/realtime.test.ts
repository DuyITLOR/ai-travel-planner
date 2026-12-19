import type { DirectMessage } from '@atp/shared';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Supabase giả: test không mở kết nối Realtime nào.
type Handler = (change: { new: unknown }) => void;
const calls: string[] = [];
let handler: Handler | null = null;
let filter: Record<string, string> | null = null;
let statusCallback: ((status: string) => void) | null = null;
let releaseSession: (() => void) | null = null;
let holdSession = false;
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
  auth: {
    getSession: async () => {
      if (holdSession) await new Promise<void>((r) => (releaseSession = r));
      return { data: { session: { access_token: 'tok' } } };
    },
  },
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

const { mergeMessages, watchThread } = await import('./realtime');

const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const PEER = '0b7e1d2c-1111-4222-8333-944455556666';

const row = {
  id: 41,
  sender_id: PEER,
  recipient_id: ME,
  kind: 'text',
  body: 'Chào bạn',
  trip_id: null,
  trip_name: null,
  invite_token: null,
  created_at: '2026-12-19T09:15:20.123456+00:00',
};

const text = (id: number, body = 'x'): DirectMessage => ({
  id,
  senderId: PEER,
  isMine: false,
  kind: 'text',
  body,
  tripInvite: null,
  createdAt: '2026-12-19T09:15:20.123Z',
});

/** Lets the pending promises of `watchThread` (session, setAuth) run. */
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  calls.length = 0;
  handler = null;
  filter = null;
  statusCallback = null;
  releaseSession = null;
  holdSession = false;
});

describe('watchThread', () => {
  it('sets the token, then subscribes to INSERTs sent by the other person only', async () => {
    watchThread(PEER, ME, () => {});
    await settle();
    expect(calls).toEqual(['setAuth:tok', `channel:direct-messages:${PEER}`, 'on', 'subscribe']);
    expect(filter).toEqual({
      event: 'INSERT',
      schema: 'public',
      table: 'direct_messages',
      filter: `sender_id=eq.${PEER}`,
    });
  });

  it('passes on rows it can read, seen from the caller, and drops the rest without throwing', async () => {
    const got: DirectMessage[] = [];
    watchThread(PEER, ME, (m) => got.push(m));
    await settle();
    for (const bad of [
      null,
      { ...row, id: '41' },
      { ...row, kind: 'sticker' },
      { ...row, created_at: 'nope' },
    ]) {
      expect(() => handler?.({ new: bad })).not.toThrow();
    }
    handler?.({ new: row });
    expect(got).toEqual([
      {
        id: 41,
        senderId: PEER,
        isMine: false,
        kind: 'text',
        body: 'Chào bạn',
        tripInvite: null,
        createdAt: '2026-12-19T09:15:20.123Z',
      },
    ]);
  });

  it('calls onSubscribed on every SUBSCRIBED so the caller can re-read missed messages', async () => {
    let subscribed = 0;
    watchThread(
      PEER,
      ME,
      () => {},
      () => (subscribed += 1),
    );
    await settle();
    statusCallback?.('SUBSCRIBED');
    statusCallback?.('CHANNEL_ERROR');
    statusCallback?.('SUBSCRIBED');
    expect(subscribed).toBe(2);
  });

  it('removes the channel when stopped', async () => {
    const stop = watchThread(PEER, ME, () => {});
    await settle();
    stop();
    expect(calls.at(-1)).toBe('removeChannel');
  });

  it('never subscribes when stopped before the session arrives', async () => {
    holdSession = true;
    const stop = watchThread(PEER, ME, () => {});
    await settle();
    stop();
    releaseSession?.();
    await settle();
    expect(calls).toEqual([]);
  });
});

describe('mergeMessages', () => {
  it('keeps one copy per id, old to new, preferring the incoming copy', () => {
    const merged = mergeMessages([text(3, 'old'), text(1)], [text(2), text(3, 'new')]);
    expect(merged.map((m) => m.id)).toEqual([1, 2, 3]);
    expect(merged[2]?.body).toBe('new');
  });

  it('returns the current list in order when nothing new came', () => {
    expect(mergeMessages([text(5), text(4)], []).map((m) => m.id)).toEqual([4, 5]);
  });
});
