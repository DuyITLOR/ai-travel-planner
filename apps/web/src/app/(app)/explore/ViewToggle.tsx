'use client';

import Link from 'next/link';
import { useSearchParams } from 'next/navigation';
import styles from '../app.module.css';

type View = 'list' | 'map';
const VIEWS: [View, string][] = [
  ['list', 'Danh sách'],
  ['map', 'Bản đồ'],
];

/**
 * Hai link Danh sách / Bản đồ (màn hẹp). Đọc URL ở client vì `q` được `SearchBox` ghi bằng
 * `replaceState`, server không biết giá trị mới nhất.
 */
export function ViewToggle({ view }: { view: View }) {
  const params = useSearchParams();
  const hrefFor = (v: View) => {
    const qs = new URLSearchParams(params.toString());
    qs.set('view', v);
    return `/explore?${qs.toString()}`;
  };

  return (
    <nav aria-label="Chế độ xem" className={styles.viewToggle}>
      {VIEWS.map(([v, label]) => (
        <Link
          key={v}
          href={hrefFor(v)}
          aria-current={view === v ? 'true' : undefined}
          className={styles.viewOption}
          scroll={false}
        >
          {label}
        </Link>
      ))}
    </nav>
  );
}
