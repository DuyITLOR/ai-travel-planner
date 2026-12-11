'use client';

import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { nextIndex } from '@/lib/posts/gallery';
import styles from './community.module.css';

export type PostImage = { src: string; alt: string };

const ARROW_LEFT = 'M15 5l-7 7 7 7';
const ARROW_RIGHT = 'M9 5l7 7-7 7';

function Arrow({ d }: { d: string }) {
  return (
    <svg
      aria-hidden="true"
      width="22"
      height="22"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={d} />
    </svg>
  );
}

/**
 * Ảnh của một bài trong bảng tin: một ảnh thì hiện trọn, nhiều ảnh thì một dải lướt ngang có nút
 * ← →. Bấm ảnh mở khung xem chi tiết: ảnh lớn bên trái (thấy trọn, qua lại bằng nút hay phím
 * ← →), `detail` (tác giả, nội dung, thích, bình luận; do server vẽ) bên phải.
 */
export function PostMedia({ images, detail }: { images: PostImage[]; detail: ReactNode }) {
  const [viewing, setViewing] = useState<number | null>(null);
  if (images.length === 0) return null;

  return (
    <>
      {images.length === 1 ? (
        <button
          type="button"
          className={styles.photoButton}
          onClick={() => setViewing(0)}
          aria-label="Xem ảnh và bình luận"
        >
          {/* Ảnh từ bucket public của Supabase; kích thước không biết trước nên dùng <img>. */}
          <img src={images[0]?.src} alt={images[0]?.alt} loading="lazy" className={styles.photo} />
        </button>
      ) : (
        <Strip images={images} onOpen={setViewing} />
      )}
      {viewing !== null && (
        <Viewer
          images={images}
          index={viewing}
          onIndex={setViewing}
          onClose={() => setViewing(null)}
        >
          {detail}
        </Viewer>
      )}
    </>
  );
}

/** Dải ảnh lướt ngang (cuộn có snap) với nút ← → hiện khi còn ảnh ở phía đó. */
function Strip({ images, onOpen }: { images: PostImage[]; onOpen: (i: number) => void }) {
  const track = useRef<HTMLUListElement>(null);
  const [edges, setEdges] = useState({ start: true, end: false });
  const [current, setCurrent] = useState(0);

  const measure = useCallback(() => {
    const el = track.current;
    if (!el) return;
    setEdges({
      start: el.scrollLeft <= 1,
      end: el.scrollLeft + el.clientWidth >= el.scrollWidth - 1,
    });
    const slides = Array.from(el.children) as HTMLElement[];
    const first = slides.findIndex((s) => s.offsetLeft + s.offsetWidth / 2 > el.scrollLeft);
    setCurrent(Math.max(0, first));
  }, []);

  useEffect(() => {
    measure();
    const el = track.current;
    if (!el) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [measure]);

  function go(step: 1 | -1) {
    const el = track.current;
    if (!el) return;
    const slides = Array.from(el.children) as HTMLElement[];
    const target =
      step === 1
        ? slides.find((s) => s.offsetLeft > el.scrollLeft + 1)
        : [...slides].reverse().find((s) => s.offsetLeft < el.scrollLeft - 1);
    el.scrollTo({
      left: target ? target.offsetLeft : step === 1 ? el.scrollWidth : 0,
      behavior: 'smooth',
    });
  }

  return (
    <div className={styles.strip}>
      <ul ref={track} className={styles.stripTrack} onScroll={measure} aria-label="Ảnh của bài">
        {images.map((img, i) => (
          <li key={img.src} className={styles.stripSlide}>
            <button
              type="button"
              className={styles.stripButton}
              onClick={() => onOpen(i)}
              aria-label={`Xem ảnh ${i + 1}/${images.length} và bình luận`}
            >
              {/* Ảnh từ bucket public của Supabase; kích thước không biết trước nên dùng <img>. */}
              <img src={img.src} alt={img.alt} loading="lazy" onLoad={measure} />
            </button>
          </li>
        ))}
      </ul>
      {!edges.start && (
        <button
          type="button"
          className={`${styles.stripArrow} ${styles.stripPrev}`}
          onClick={() => go(-1)}
          aria-label="Ảnh trước"
        >
          <Arrow d={ARROW_LEFT} />
        </button>
      )}
      {!edges.end && (
        <button
          type="button"
          className={`${styles.stripArrow} ${styles.stripNext}`}
          onClick={() => go(1)}
          aria-label="Ảnh sau"
        >
          <Arrow d={ARROW_RIGHT} />
        </button>
      )}
      <span className={styles.stripCount} aria-hidden="true">
        {current + 1}/{images.length}
      </span>
    </div>
  );
}

/** Khung xem chi tiết: `<dialog>` modal, nên có sẵn Esc để đóng và giữ focus bên trong. */
function Viewer({
  images,
  index,
  onIndex,
  onClose,
  children,
}: {
  images: PostImage[];
  index: number;
  onIndex: (i: number) => void;
  onClose: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const image = images[index];
  const many = images.length > 1;

  useEffect(() => {
    const el = dialog.current;
    if (!el) return;
    // Strict Mode (dev) chạy effect hai lần: chỉ mở khi chưa mở. Không gọi close() khi dọn dẹp:
    // close() phát sự kiện `close`, `onClose` sẽ tắt khung ngay sau khi vừa mở. Gỡ <dialog>
    // khỏi trang (khi `viewing` về null) là đủ để đóng.
    if (!el.open) el.showModal();
    // Trang phía sau không cuộn theo khi lướt trong khung.
    const before = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = before;
    };
  }, []);

  return (
    <dialog
      ref={dialog}
      className={styles.viewer}
      aria-label="Ảnh và bình luận của bài"
      onClose={onClose}
      onKeyDown={(e) => {
        if (!many) return;
        const target = e.target as HTMLElement;
        if (target.closest('input, textarea')) return;
        if (e.key === 'ArrowRight') onIndex(nextIndex(index, 1, images.length));
        if (e.key === 'ArrowLeft') onIndex(nextIndex(index, -1, images.length));
      }}
    >
      <div className={styles.viewerStage}>
        {/* Ảnh hiện trọn trong khung (object-fit: contain), không cắt. */}
        <img src={image?.src} alt={image?.alt} className={styles.viewerImage} />
        <button
          type="button"
          className={`${styles.viewerRound} ${styles.viewerClose}`}
          onClick={() => dialog.current?.close()}
          aria-label="Đóng"
        >
          <svg
            aria-hidden="true"
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
          >
            <path d="M6 6l12 12M18 6L6 18" />
          </svg>
        </button>
        {many && index > 0 && (
          <button
            type="button"
            className={`${styles.viewerRound} ${styles.viewerPrev}`}
            onClick={() => onIndex(index - 1)}
            aria-label="Ảnh trước"
          >
            <Arrow d={ARROW_LEFT} />
          </button>
        )}
        {many && index < images.length - 1 && (
          <button
            type="button"
            className={`${styles.viewerRound} ${styles.viewerNext}`}
            onClick={() => onIndex(index + 1)}
            aria-label="Ảnh sau"
          >
            <Arrow d={ARROW_RIGHT} />
          </button>
        )}
        {many && (
          <span className={styles.viewerCount} aria-live="polite">
            {index + 1}/{images.length}
          </span>
        )}
      </div>
      <aside className={styles.viewerSide}>{children}</aside>
    </dialog>
  );
}
