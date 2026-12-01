'use client';

import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { fold } from '@/lib/places/filter';
import appStyles from '../app.module.css';
import styles from './community.module.css';

export type PlaceOption = { id: string; name: string; district: string };

/**
 * Nút icon "Gắn địa điểm": mở khung tìm (không phân biệt dấu) và danh sách.
 * Có kiểm soát: nơi dùng giữ địa điểm đã chọn và tự hiện nhãn ở chỗ phù hợp.
 */
export function PlacePicker({
  places,
  selected,
  onChange,
}: {
  places: PlaceOption[];
  selected: PlaceOption | null;
  onChange: (place: PlaceOption | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const listId = useId();

  useEffect(() => {
    if (!open) return;
    searchRef.current?.focus();
    const onDown = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [open]);

  const matches = useMemo(() => {
    const words = fold(query).split(/\s+/).filter(Boolean);
    const hits = words.length
      ? places.filter((p) => {
          const hay = fold(`${p.name} ${p.district}`);
          return words.every((w) => hay.includes(w));
        })
      : places;
    return hits.slice(0, 50);
  }, [places, query]);

  /** Đóng khung; trả focus về icon để người dùng bàn phím không bị rơi về đầu trang. */
  function close(returnFocus = true) {
    setOpen(false);
    setQuery('');
    if (returnFocus) buttonRef.current?.focus();
  }

  function choose(p: PlaceOption | null) {
    onChange(p);
    close();
  }

  return (
    <div
      ref={rootRef}
      className={styles.picker}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.stopPropagation();
          close();
        }
      }}
      onBlur={(e) => {
        // Tab ra khỏi khung thì đóng lại.
        if (open && !rootRef.current?.contains(e.relatedTarget as Node | null)) close(false);
      }}
    >
      <button
        ref={buttonRef}
        type="button"
        className={`${styles.icon} ${selected ? styles.iconActive : ''}`}
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-label={selected ? `Đổi địa điểm (đang gắn ${selected.name})` : 'Gắn địa điểm'}
        title="Gắn địa điểm"
        onClick={() => setOpen((v) => !v)}
      >
        <svg
          aria-hidden="true"
          width="22"
          height="22"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinecap="round"
          strokeLinejoin="round"
        >
          <path d="M12 21s-7-6.2-7-11a7 7 0 0 1 14 0c0 4.8-7 11-7 11z" />
          <circle cx="12" cy="10" r="2.5" />
        </svg>
      </button>

      {open && (
        <div className={styles.popover}>
          <label htmlFor={`${listId}-q`} className={appStyles.sr}>
            Tìm địa điểm
          </label>
          <input
            id={`${listId}-q`}
            ref={searchRef}
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Tìm địa điểm…"
            autoComplete="off"
            className={styles.popoverSearch}
          />
          <ul id={listId} className={styles.popoverList} aria-label="Địa điểm">
            {matches.length === 0 ? (
              <li className={`${styles.note} ${styles.emptyHint}`}>Không tìm thấy địa điểm.</li>
            ) : (
              matches.map((p) => (
                <li key={p.id}>
                  <button
                    type="button"
                    className={styles.popoverItem}
                    aria-current={selected?.id === p.id ? 'true' : undefined}
                    onClick={() => choose(p)}
                  >
                    <span className={styles.name}>{p.name}</span>
                    <span className={styles.note}>{p.district}</span>
                  </button>
                </li>
              ))
            )}
          </ul>
        </div>
      )}
    </div>
  );
}
