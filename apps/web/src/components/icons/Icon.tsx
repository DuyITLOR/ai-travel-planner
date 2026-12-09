import type { ReactNode } from 'react';

export type IconProps = { size?: number; className?: string };

/** Khung chung của icon nét 24×24, tô bằng `currentColor`. Trang trí: luôn `aria-hidden`. */
export function Icon({ size = 20, className, children }: IconProps & { children: ReactNode }) {
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {children}
    </svg>
  );
}
