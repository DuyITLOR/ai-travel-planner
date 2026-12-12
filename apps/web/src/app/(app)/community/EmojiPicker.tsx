'use client';

import { useEffect, useId, useRef, useState } from 'react';
import { EMOJI_GROUPS } from '@/lib/posts/emoji';
import styles from './community.module.css';

/**
 * Nút icon "Chèn emoji": mở bảng emoji theo nhóm. Chọn xong bảng vẫn mở để chèn tiếp; Esc, bấm
 * ra ngoài hay Tab ra khỏi bảng thì đóng.
 */
export function EmojiPicker({
  onPick,
  disabled,
}: {
  onPick: (emoji: string) => void;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelId = useId();

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [open]);

  return (
    <div
      ref={rootRef}
      className={styles.picker}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.stopPropagation();
          setOpen(false);
          buttonRef.current?.focus();
        }
      }}
      onBlur={(e) => {
        if (open && !rootRef.current?.contains(e.relatedTarget as Node | null)) setOpen(false);
      }}
    >
      <button
        ref={buttonRef}
        type="button"
        className={`${styles.icon} ${open ? styles.iconActive : ''}`}
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        aria-label="Chèn emoji"
        title="Chèn emoji"
        disabled={disabled}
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
          <circle cx="12" cy="12" r="9" />
          <path d="M8.5 14.5a4.5 4.5 0 0 0 7 0" />
          <path d="M9 9.5h.01M15 9.5h.01" strokeWidth="2.6" />
        </svg>
      </button>

      {open && (
        <div id={panelId} className={`${styles.popover} ${styles.emojiPanel}`}>
          {EMOJI_GROUPS.map((group) => (
            <section key={group.label} aria-label={group.label} className={styles.emojiGroup}>
              <h3 className={styles.emojiGroupTitle}>{group.label}</h3>
              <div className={styles.emojiGrid}>
                {group.emojis.map((emoji) => (
                  <button
                    key={emoji}
                    type="button"
                    className={styles.emojiButton}
                    aria-label={`Chèn ${emoji}`}
                    onClick={() => onPick(emoji)}
                  >
                    {emoji}
                  </button>
                ))}
              </div>
            </section>
          ))}
        </div>
      )}
    </div>
  );
}
