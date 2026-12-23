'use client';

import { useEffect, useId, useRef } from 'react';
import { COMPANIONS_PATH } from '@/lib/auth/routes';
import styles from './companions.module.css';
import { SuggestionsLink } from './SuggestionsLink';

/**
 * Ô tìm người theo tên (docs/contract/companions.md mục 4.6): form GET, nên từ khoá nằm ở `?q=` và
 * còn nguyên khi trang tải lại sau một lần chặn hay báo cáo.
 */
export function SearchForm({ q, error }: { q: string; error: string | null }) {
  const inputId = useId();
  const errorId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  // Xoá xong thì link vừa bấm biến mất: đưa focus về ô tìm thay vì để rơi về đầu trang.
  const cleared = useRef(false);
  useEffect(() => {
    if (!q && cleared.current) inputRef.current?.focus();
    cleared.current = false;
  }, [q]);
  return (
    <form action={COMPANIONS_PATH} role="search" className={styles.searchForm}>
      <label htmlFor={inputId} className={styles.searchLabel}>
        Tìm người theo tên
      </label>
      <div className={styles.searchRow}>
        <input
          // Ô không điều khiển: `q` của URL đổi (Xoá tìm kiếm, Back/Forward) thì dựng lại ô.
          key={q}
          ref={inputRef}
          autoFocus={error !== null}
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
          <SuggestionsLink
            text="Xoá tìm kiếm"
            className={styles.outlineButton}
            onNavigate={() => {
              cleared.current = true;
            }}
          />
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
