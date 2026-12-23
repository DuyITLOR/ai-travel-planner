'use client';

import Link from 'next/link';
import { useId } from 'react';
import { COMPANIONS_PATH } from '@/lib/auth/routes';
import styles from './companions.module.css';

/**
 * Ô tìm người theo tên (docs/contract/companions.md mục 4.6): form GET, nên từ khoá nằm ở `?q=` và
 * còn nguyên khi trang tải lại sau một lần chặn hay báo cáo.
 */
export function SearchForm({ q, error }: { q: string; error: string | null }) {
  const inputId = useId();
  const errorId = useId();
  return (
    <form action={COMPANIONS_PATH} role="search" className={styles.searchForm}>
      <label htmlFor={inputId} className={styles.searchLabel}>
        Tìm người theo tên
      </label>
      <div className={styles.searchRow}>
        <input
          // Ô không điều khiển: `q` của URL đổi (Xoá tìm kiếm, Back/Forward) thì dựng lại ô.
          key={q}
          id={inputId}
          name="q"
          type="search"
          enterKeyHint="search"
          autoComplete="off"
          defaultValue={q}
          placeholder="Vd: Tuấn Kiệt"
          aria-invalid={error !== null}
          aria-describedby={error === null ? undefined : errorId}
          className={styles.searchInput}
        />
        <button type="submit" className={styles.pillButton}>
          Tìm
        </button>
        {q && (
          <Link href={COMPANIONS_PATH} className={styles.outlineButton}>
            Xoá tìm kiếm
          </Link>
        )}
      </div>
      {error !== null && (
        <p id={errorId} role="alert" className={styles.searchError}>
          {error}
        </p>
      )}
    </form>
  );
}
