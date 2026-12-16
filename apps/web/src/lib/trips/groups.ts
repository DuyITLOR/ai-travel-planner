import type { Trip } from '@atp/shared';

/** Một nhóm có thể lưu lịch vào (docs/contract/itineraries.md 3.2 "Lưu vào nhóm"). */
export type GroupOption = {
  id: string;
  name: string;
  memberCount: number;
  budgetVnd: number;
  lowestCapVnd: number | null;
};

export function groupOptions(trips: Trip[]): GroupOption[] {
  return trips.map((t) => ({
    id: t.id,
    name: t.name,
    memberCount: t.members.length,
    budgetVnd: t.budgetVnd,
    lowestCapVnd: t.lowestCapVnd,
  }));
}

/**
 * Nhóm chọn sẵn từ `?trip=` của URL: chỉ khi đó đúng là một nhóm của người dùng. Giá trị lạ
 * (gõ tay, nhóm đã rời) thì lưu riêng, không gửi một `tripId` mà api sẽ trả 404.
 */
export function pickGroup(groups: GroupOption[], wanted: unknown): string | null {
  if (typeof wanted !== 'string') return null;
  return groups.some((g) => g.id === wanted) ? wanted : null;
}

/**
 * Các ô của form Agent khi lập cho một nhóm đã có: số người, tổng tiền và cap thấp nhất lấy từ
 * nhóm, không hỏi lại. Nhóm chỉ có một người thì như đi một mình.
 */
export function groupFormValues(g: GroupOption): {
  who: 'solo' | 'group';
  groupSize: number;
  budgetTotalVnd: number;
  lowestCapVnd: number;
} {
  return {
    who: g.memberCount > 1 ? 'group' : 'solo',
    groupSize: Math.max(g.memberCount, 2),
    budgetTotalVnd: g.budgetVnd,
    lowestCapVnd: g.lowestCapVnd ?? 0,
  };
}
