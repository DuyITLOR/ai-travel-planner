import { fold } from './filter';

/** Các trường được tìm trên trang Khám phá. */
export type Searchable = {
  name: string;
  nameEn: string | null;
  district: string;
  categoryLabel: string;
};

/** Bỏ dấu, chữ thường, mọi thứ không phải chữ hay số thành một khoảng trắng. */
function words(text: string): string {
  return fold(text)
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();
}

export function searchText(row: Searchable): string {
  return `${row.name} ${row.nameEn ?? ''} ${row.district} ${row.categoryLabel}`;
}

/** Mọi từ của `q` (không dấu) phải có trong `hay`. Từ khoá rỗng khớp tất cả. */
export function matchesQuery(hay: string, q: string): boolean {
  const terms = words(q).split(' ').filter(Boolean);
  if (terms.length === 0) return true;
  const folded = words(hay);
  return terms.every((t) => folded.includes(t));
}

/**
 * Tối đa `n` dòng khớp `q`. Tên bắt đầu bằng từ khoá lên trước, rồi tên có một từ bắt đầu bằng
 * từ khoá, rồi khớp ở chỗ khác; cùng hạng giữ thứ tự gốc. Từ khoá chỉ có khoảng trắng → `[]`.
 */
export function rankSuggestions<T extends Searchable>(rows: T[], q: string, n: number): T[] {
  const query = words(q);
  if (!query) return [];
  const rank = (row: T) => {
    const name = words(row.name);
    if (name.startsWith(query)) return 0;
    if (` ${name}`.includes(` ${query}`)) return 1;
    return 2;
  };
  return rows
    .filter((row) => matchesQuery(searchText(row), q))
    .map((row, index) => ({ row, index, rank: rank(row) }))
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .slice(0, n)
    .map(({ row }) => row);
}

/**
 * Sự kiện `SearchBox` phát trên `window` khi chọn một gợi ý; `ExploreResults` nghe nó. Gửi kèm
 * từ khoá lúc chọn để bên nghe áp đúng từ khoá đó (URL có thể chưa kịp cập nhật).
 */
export const PICK_PLACE_EVENT = 'atp:pick-place';
export type PickPlaceDetail = { id: string; q: string };
