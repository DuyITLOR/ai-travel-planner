/** Ảnh kế tiếp khi bấm ← → trong khung xem: dừng ở hai đầu, không quay vòng. */
export function nextIndex(index: number, step: 1 | -1, count: number): number {
  if (count <= 0) return 0;
  return Math.min(count - 1, Math.max(0, index + step));
}
