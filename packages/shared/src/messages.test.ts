import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  DIRECT_MESSAGE_MAX,
  DirectConversations,
  DirectMessage,
  DirectMessageInput,
  DirectThread,
  DirectUser,
  MESSAGES_PROBLEMS,
  TripInviteInput,
  isKnownMessage,
  rowToDirectMessage,
} from './messages';

const contract = readFileSync(
  new URL('../../../docs/contract/messages.md', import.meta.url),
  'utf8',
);

/** Mọi khối ```json sau tiêu đề `heading`, tới tiêu đề kế tiếp. */
function examplesAfter(heading: string): unknown[] {
  const from = contract.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const rest = contract.slice(from + heading.length);
  const end = rest.search(/\n#{2,3} /);
  const section = end === -1 ? rest : rest.slice(0, end);
  return [...section.matchAll(/```json\n([\s\S]*?)\n```/g)].map((m) => JSON.parse(m[1] ?? 'null'));
}

const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const OTHER = '0b7e1d2c-1111-4222-8333-944455556666';

function text(over: Record<string, unknown> = {}) {
  return {
    id: 42,
    senderId: ME,
    isMine: true,
    kind: 'text',
    body: 'chào',
    tripInvite: null,
    createdAt: '2026-12-19T05:20:11.000Z',
    ...over,
  };
}

describe('ví dụ trong contract (docs/contract/messages.md mục 3)', () => {
  it('User và hai Message đều parse được', () => {
    const [user] = examplesAfter('### 3.1 User');
    expect(DirectUser.parse(user).displayName).toBe('Minh');
    const [textMessage, invite] = examplesAfter('### 3.2 Message').map((m) =>
      DirectMessage.parse(m),
    );
    expect(textMessage?.kind).toBe('text');
    expect(invite?.tripInvite?.tripName).toBe('Cuối tuần Sài Gòn');
    expect(invite?.tripInvite?.token).toHaveLength(43);
  });

  it('Conversations và Thread theo mục 4.1, 4.2', () => {
    const user = { userId: OTHER, displayName: 'Minh', avatarPath: null };
    expect(
      DirectConversations.parse({ conversations: [{ user, lastMessage: text() }] }).conversations,
    ).toHaveLength(1);
    const thread = DirectThread.parse({ user, messages: [text()], hasMore: false });
    expect(thread.hasMore).toBe(false);
    const many = Array.from({ length: 51 }, (_, i) => text({ id: i + 1 }));
    expect(DirectThread.safeParse({ user, messages: many, hasMore: true }).success).toBe(false);
  });

  it('bảng lỗi mục 2 khớp MESSAGES_PROBLEMS', () => {
    const rows = [...contract.matchAll(/^\| `([a-z-]+)` +\| (\d{3}) +\| ([^|]+?) +\|/gm)].map(
      (m) => [m[1], Number(m[2]), m[3]],
    );
    const inCode = Object.entries(MESSAGES_PROBLEMS).map(([slug, p]) => [slug, p.status, p.title]);
    expect(rows.sort()).toEqual(inCode.sort());
  });
});

describe('DirectMessage (mục 3.2)', () => {
  it('id là số nguyên dương an toàn', () => {
    for (const id of [0, -1, 1.5, '42', Number.MAX_SAFE_INTEGER + 2]) {
      expect(DirectMessage.safeParse(text({ id })).success, String(id)).toBe(false);
    }
  });

  it('bỏ qua trường lạ, nhận kind lạ nhưng không hiện nó (mục 6)', () => {
    expect(DirectMessage.parse(text({ mood: 'vui' })).body).toBe('chào');
    const poll = DirectMessage.parse(text({ kind: 'poll', body: null }));
    expect(isKnownMessage(poll)).toBe(false);
    expect(isKnownMessage(DirectMessage.parse(text()))).toBe(true);
  });

  it('lời mời của trip đã xoá có tripId null', () => {
    const m = DirectMessage.parse(
      text({
        kind: 'trip_invite',
        body: null,
        tripInvite: { tripId: null, tripName: 'Đà Lạt', token: 'abc' },
      }),
    );
    expect(isKnownMessage(m)).toBe(true);
  });
});

describe('DirectMessageInput (mục 4.3)', () => {
  it('bỏ khoảng trắng hai đầu, đổi CRLF thành \\n', () => {
    const r = DirectMessageInput.parse({ userId: OTHER, body: '  chào\r\nbạn  ' });
    expect(r.body).toBe('chào\nbạn');
  });

  it(`nhận đúng ${DIRECT_MESSAGE_MAX} điểm mã, từ chối hơn`, () => {
    const max = 'ạ'.repeat(DIRECT_MESSAGE_MAX);
    expect(DirectMessageInput.safeParse({ userId: OTHER, body: max }).success).toBe(true);
    // Một emoji là một điểm mã nhưng hai đơn vị UTF-16: vẫn tính là một ký tự.
    const emoji = '😀'.repeat(DIRECT_MESSAGE_MAX);
    expect(DirectMessageInput.safeParse({ userId: OTHER, body: emoji }).success).toBe(true);
    expect(DirectMessageInput.safeParse({ userId: OTHER, body: `${max}a` }).success).toBe(false);
  });

  it('từ chối tin rỗng, tab và ký tự điều khiển', () => {
    for (const body of ['', '   \n ', 'a\tb', 'a\u0000b', 'a\u0085b']) {
      expect(DirectMessageInput.safeParse({ userId: OTHER, body }).success, body).toBe(false);
    }
  });

  it('từ chối id không phải UUID có gạch', () => {
    for (const userId of ['nope', OTHER.replaceAll('-', ''), `{${OTHER}}`]) {
      expect(DirectMessageInput.safeParse({ userId, body: 'chào' }).success, userId).toBe(false);
    }
  });
});

describe('TripInviteInput (mục 4.4)', () => {
  it('cần hai UUID', () => {
    expect(TripInviteInput.safeParse({ userId: OTHER, tripId: ME }).success).toBe(true);
    expect(TripInviteInput.safeParse({ userId: OTHER, tripId: 'nope' }).success).toBe(false);
  });
});

describe('rowToDirectMessage (Realtime)', () => {
  const row = {
    id: 7,
    sender_id: OTHER,
    recipient_id: ME,
    kind: 'text',
    body: 'chào',
    trip_id: null,
    trip_name: null,
    invite_token: null,
    created_at: '2026-12-19T05:20:11.123456+00:00',
  };

  it('đổi dòng thành Message, isMine theo người đọc', () => {
    expect(rowToDirectMessage(row, ME)).toEqual({
      id: 7,
      senderId: OTHER,
      isMine: false,
      kind: 'text',
      body: 'chào',
      tripInvite: null,
      createdAt: '2026-12-19T05:20:11.123Z',
    });
    expect(rowToDirectMessage(row, OTHER)?.isMine).toBe(true);
  });

  it('lời mời giữ tên và token', () => {
    const invite = {
      ...row,
      kind: 'trip_invite',
      body: null,
      trip_id: ME,
      trip_name: 'Đà Lạt',
      invite_token: 'abc',
    };
    expect(rowToDirectMessage(invite, ME)?.tripInvite).toEqual({
      tripId: ME,
      tripName: 'Đà Lạt',
      token: 'abc',
    });
  });

  it('bỏ dòng sai hình hay loại lạ', () => {
    expect(rowToDirectMessage(null, ME)).toBeNull();
    expect(rowToDirectMessage({ ...row, id: '7' }, ME)).toBeNull();
    expect(rowToDirectMessage({ ...row, created_at: 'hôm qua' }, ME)).toBeNull();
    expect(rowToDirectMessage({ ...row, kind: 'poll' }, ME)).toBeNull();
  });
});
