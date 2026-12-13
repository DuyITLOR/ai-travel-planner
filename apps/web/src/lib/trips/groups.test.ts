import type { Trip } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import { groupOptions, pickGroup } from './groups';

const trip = (id: string, members: number): Trip => ({
  id,
  name: `Nhóm ${id}`,
  ownerId: 'u0',
  budgetVnd: 2_000_000,
  lowestCapVnd: 300_000,
  members: Array.from({ length: members }, (_, i) => ({
    userId: `u${i}`,
    displayName: `Người ${i}`,
    capVnd: null,
    isOwner: i === 0,
    isMe: i === 0,
  })),
  invite: null,
  createdAt: '2026-12-11T00:00:00.000Z',
});

describe('groupOptions', () => {
  it('giữ id, tên, số thành viên, tổng ngân sách và cap thấp nhất', () => {
    expect(groupOptions([trip('a', 3)])).toEqual([
      { id: 'a', name: 'Nhóm a', memberCount: 3, budgetVnd: 2_000_000, lowestCapVnd: 300_000 },
    ]);
  });
});

describe('pickGroup', () => {
  const groups = groupOptions([trip('a', 2), trip('b', 1)]);

  it('chọn nhóm của người dùng', () => {
    expect(pickGroup(groups, 'b')).toBe('b');
  });

  it('giá trị lạ, mảng hay thiếu thì lưu riêng', () => {
    expect(pickGroup(groups, 'c')).toBeNull();
    expect(pickGroup(groups, ['a'])).toBeNull();
    expect(pickGroup(groups, undefined)).toBeNull();
    expect(pickGroup([], 'a')).toBeNull();
  });
});
