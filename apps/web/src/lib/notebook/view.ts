import type { Notebook, Visit } from '@atp/shared';

// Ghép sổ của api (chỉ có id địa điểm) với danh sách địa điểm web đọc từ bảng `places`.

type Place = { id: string; district: string };

export type SavedEntry<P extends Place> = { place: P; savedAt: string };
export type VisitEntry<P extends Place> = { place: P; visit: Visit };

export type NotebookStats = {
  /** Số nơi đã check-in. */
  visited: number;
  /** Số địa điểm của cả hệ thống. */
  total: number;
  /** Số quận khác nhau trong các nơi đã check-in. */
  districts: number;
  /** Phần trăm đã đi, làm tròn tới số nguyên. */
  percent: number;
};

export type NotebookLists<P extends Place> = {
  /** Đã lưu mà chưa check-in, theo thứ tự của api (mới lưu trước). */
  wantToGo: SavedEntry<P>[];
  /** Đã check-in, mới trước. */
  visited: VisitEntry<P>[];
  stats: NotebookStats;
};

/**
 * Tách "Muốn đi" và "Đã đi". Nơi đã check-in không nằm trong Muốn đi dù vẫn được lưu; id không
 * có trong `places` (địa điểm đã bị xoá) bị bỏ qua.
 */
export function notebookLists<P extends Place>(
  notebook: Notebook,
  places: readonly P[],
): NotebookLists<P> {
  const byId = new Map(places.map((p) => [p.id, p]));
  const visited = notebook.visits.flatMap((visit) => {
    const place = byId.get(visit.placeId);
    return place ? [{ place, visit }] : [];
  });
  const visitedIds = new Set(visited.map((v) => v.place.id));
  const wantToGo = notebook.saved.flatMap((s) => {
    const place = byId.get(s.placeId);
    return place && !visitedIds.has(place.id) ? [{ place, savedAt: s.savedAt }] : [];
  });
  const total = places.length;
  return {
    wantToGo,
    visited,
    stats: {
      visited: visited.length,
      total,
      districts: new Set(visited.map((v) => v.place.district)).size,
      percent: total > 0 ? Math.round((visited.length * 100) / total) : 0,
    },
  };
}

const DATE = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

/** Ngày của một thời điểm UTC theo giờ Sài Gòn: "08/12/2026". */
export function dateLabel(iso: string): string {
  return DATE.format(new Date(iso));
}

/** "★★★★☆" cho 4 sao; số ngoài 0–5 bị kẹp lại. */
export function starText(rating: number): string {
  const full = Math.max(0, Math.min(5, Math.round(rating)));
  return '★'.repeat(full) + '☆'.repeat(5 - full);
}

/** "4,6" như mockup (dấu phẩy thập phân của tiếng Việt). */
export function averageLabel(average: number): string {
  return average.toLocaleString('vi-VN', { minimumFractionDigits: 1, maximumFractionDigits: 1 });
}
