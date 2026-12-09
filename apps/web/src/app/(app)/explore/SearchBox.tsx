'use client';

import { useSearchParams } from 'next/navigation';
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { PICK_PLACE_EVENT, rankSuggestions, type PickPlaceDetail } from '@/lib/places/search';
import type { Category } from '@/lib/places/types';
import styles from '../app.module.css';
import { CategoryIcon } from '../CategoryIcon';

const MAX_SUGGESTIONS = 6;

/** Dòng nhẹ cho gợi ý: chỉ những trường được tìm và hiển thị. */
export type SearchPlace = {
  id: string;
  name: string;
  nameEn: string | null;
  category: Category;
  categoryLabel: string;
  district: string;
};

/**
 * Ô tìm của trang Khám phá, nằm trong form GET của server (`name="q"`). Mỗi lần gõ, `q` được ghi
 * vào URL bằng `replaceState` để `ExploreResults` (đọc `useSearchParams`) lọc lại danh sách và
 * bản đồ. Chọn một gợi ý phát sự kiện `PICK_PLACE_EVENT` trên `window`; `ExploreResults` nghe nó.
 * Chữ trong ô đi theo `q` của URL: URL đổi từ nơi khác (Xoá lọc, Back/Forward) thì ô đổi theo.
 */
export function SearchBox({ places }: { places: SearchPlace[] }) {
  const uid = useId();
  const listId = `${uid}-list`;
  const optionId = (id: string) => `${uid}-option-${id}`;
  const inputRef = useRef<HTMLInputElement>(null);
  const urlQ = useSearchParams().get('q') ?? '';
  const [value, setValue] = useState(urlQ);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  // Các `q` ô này tự ghi vào URL. `replaceState` tới `useSearchParams` trễ một nhịp, nên một
  // giá trị cũ của chính ô này có thể về sau khi đã gõ thêm: chỉ lấy theo URL khi `q` không do
  // ô này ghi (Xoá lọc, Back/Forward), không thì chữ đang gõ bị ghi đè.
  const written = useRef(new Set([urlQ]));
  useEffect(() => {
    if (written.current.has(urlQ)) return;
    written.current = new Set([urlQ]);
    setValue(urlQ);
    setOpen(false);
    setActive(-1);
  }, [urlQ]);

  const suggestions = useMemo(
    () => rankSuggestions(places, value, MAX_SUGGESTIONS),
    [places, value],
  );
  const expanded = open && suggestions.length > 0;
  const activeItem = expanded && active >= 0 ? suggestions[active] : undefined;

  const change = (next: string) => {
    setValue(next);
    setOpen(true);
    setActive(-1);
    written.current.add(next.trim() ? next : '');
    syncQuery(next);
  };

  const pick = (id: string) => {
    setOpen(false);
    setActive(-1);
    window.dispatchEvent(
      new CustomEvent<PickPlaceDetail>(PICK_PLACE_EVENT, { detail: { id, q: value } }),
    );
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // Đang gõ Telex/IME (Safari báo phím kết thúc bằng keyCode 229): bỏ qua.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const count = suggestions.length;
    switch (event.key) {
      case 'ArrowDown':
        if (count === 0) return;
        event.preventDefault();
        setOpen(true);
        setActive((i) => (expanded ? (i + 1) % count : 0));
        return;
      case 'ArrowUp':
        if (count === 0) return;
        event.preventDefault();
        setOpen(true);
        setActive((i) => (expanded ? (i <= 0 ? count - 1 : i - 1) : count - 1));
        return;
      case 'Enter':
        // Không có gợi ý đang chọn thì để form submit như cũ (mang theo `q`).
        if (!activeItem) return;
        event.preventDefault();
        pick(activeItem.id);
        return;
      case 'Escape':
        if (expanded) {
          event.preventDefault();
          setOpen(false);
          setActive(-1);
        } else if (value) {
          event.preventDefault();
          change('');
          setOpen(false);
        }
        return;
    }
  };

  const clear = () => {
    change('');
    setOpen(false);
    inputRef.current?.focus();
  };

  return (
    <div className={styles.search}>
      <label htmlFor="explore-q" className={styles.sr}>
        Tìm địa điểm
      </label>
      <svg
        aria-hidden="true"
        className={styles.searchIcon}
        width="20"
        height="20"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <circle cx="11" cy="11" r="7" />
        <path d="m20 20-3.5-3.5" />
      </svg>
      <input
        ref={inputRef}
        id="explore-q"
        name="q"
        type="text"
        enterKeyHint="search"
        autoComplete="off"
        role="combobox"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-expanded={expanded}
        aria-activedescendant={activeItem ? optionId(activeItem.id) : undefined}
        value={value}
        onChange={(event) => change(event.target.value)}
        onKeyDown={onKeyDown}
        onFocus={() => setOpen(true)}
        onBlur={() => {
          setOpen(false);
          setActive(-1);
        }}
        placeholder="Tìm quán ăn, bảo tàng, cà phê…"
        className={`${styles.searchInput} ${styles.searchInputClearable}`}
      />
      {value && (
        <button
          type="button"
          className={styles.searchClear}
          aria-label="Xoá từ khoá"
          onClick={clear}
        >
          <svg
            aria-hidden="true"
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
          >
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      )}
      <ul
        id={listId}
        role="listbox"
        aria-label="Gợi ý địa điểm"
        className={styles.suggestions}
        hidden={!expanded}
      >
        {expanded &&
          suggestions.map((p, i) => (
            <li
              key={p.id}
              id={optionId(p.id)}
              role="option"
              aria-selected={i === active}
              className={`${styles.suggestion} ${i === active ? styles.suggestionActive : ''}`}
              // Giữ focus ở ô tìm: blur sẽ đóng danh sách trước khi click kịp chạy.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(p.id)}
            >
              <span className={styles.suggestionIcon}>
                <CategoryIcon category={p.category} size={20} />
              </span>
              <span className={styles.suggestionBody}>
                <span className={styles.suggestionName}>{p.name}</span>
                <span className={styles.suggestionMeta}>
                  {p.categoryLabel} · {p.district}
                </span>
              </span>
            </li>
          ))}
      </ul>
    </div>
  );
}

/** Ghi `q` vào URL hiện tại mà không tải lại server; Next đồng bộ nó vào `useSearchParams`. */
function syncQuery(q: string) {
  const url = new URL(window.location.href);
  if (q.trim()) url.searchParams.set('q', q);
  else url.searchParams.delete('q');
  window.history.replaceState(null, '', `${url.pathname}${url.search}${url.hash}`);
}
