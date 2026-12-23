import { beforeEach, describe, expect, it, vi } from 'vitest';

const fetchSuggestions = vi.fn();
const searchCompanions = vi.fn();
vi.mock('@/lib/companions/api', () => ({ fetchSuggestions, searchCompanions }));

const { loadPeople } = await import('./load-people');

const person = {
  userId: '0b7e1d2c-1111-4222-8333-944455556666',
  displayName: 'Tuấn Kiệt',
  bio: null,
  avatarPath: null,
  sharedInterests: [],
  pace: null,
  dailyBudget: null,
  reasons: [],
};

beforeEach(() => {
  fetchSuggestions.mockReset();
  searchCompanions.mockReset();
});

describe('loadPeople', () => {
  it('đang tìm: chỉ gọi search, không gọi gợi ý (nên không gọi model), thẻ không có điểm', async () => {
    searchCompanions.mockResolvedValue({
      state: 'ok',
      isPublic: true,
      items: [person],
      hasMore: true,
    });
    const people = await loadPeople({ q: 'kiệt', active: true, error: null });
    expect(searchCompanions).toHaveBeenCalledWith('kiệt');
    expect(fetchSuggestions).not.toHaveBeenCalled();
    expect(people).toMatchObject({ scoredBy: null, hasMore: true });
    expect(people.rows[0]).toMatchObject({ name: 'Tuấn Kiệt', score: null });
  });

  it('không tìm, hay q sai luật: chỉ gọi gợi ý', async () => {
    fetchSuggestions.mockResolvedValue({
      state: 'ok',
      isPublic: true,
      items: [{ ...person, score: 82 }],
      scoredBy: 'model',
    });
    for (const error of [null, 'Gõ từ 2 đến 40 ký tự.']) {
      const people = await loadPeople({ q: error ? 'a' : '', active: false, error });
      expect(people).toMatchObject({ scoredBy: 'model', hasMore: false });
      expect(people.rows[0]?.score).toBe(82);
    }
    expect(searchCompanions).not.toHaveBeenCalled();
  });
});
