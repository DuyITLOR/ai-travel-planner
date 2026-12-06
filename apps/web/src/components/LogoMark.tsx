import { useId } from 'react';

/**
 * Logo: kính lúp có ghim bản đồ, khoét trong ô vuông bo góc. Màu ô là `currentColor`; kính lúp,
 * cán và ghim là phần khoét (mask) nên lộ nền phía sau, đặt trên nền sáng hay tối đều được.
 * Cùng hình với `src/app/icon.svg` (favicon). Trang trí: luôn `aria-hidden`, chữ đi kèm là tên app.
 */
export function LogoMark({ size = 36, className }: { size?: number; className?: string }) {
  // Mỗi lần render một id mask riêng, hai logo trên cùng trang không giẫm lên nhau.
  const maskId = `logo-cut-${useId()}`;
  return (
    <svg
      aria-hidden="true"
      className={className}
      width={size}
      height={size}
      viewBox="48 32 432 432"
    >
      <mask id={maskId} maskUnits="userSpaceOnUse" x="48" y="32" width="432" height="432">
        <rect x="48" y="32" width="432" height="432" fill="#fff" />
        <line x1="182" y1="336" x2="20" y2="498" stroke="#000" strokeWidth="46" />
        <circle cx="268" cy="250" r="123" fill="none" stroke="#000" strokeWidth="34" />
        <path
          d="M12 21s-7-6.2-7-11a7 7 0 0 1 14 0c0 4.8-7 11-7 11z"
          transform="translate(268 250) scale(7) translate(-12 -12)"
          fill="#000"
        />
        <circle cx="268" cy="236" r="18" fill="#fff" />
      </mask>
      <rect
        x="48"
        y="32"
        width="432"
        height="432"
        rx="64"
        fill="currentColor"
        mask={`url(#${maskId})`}
      />
    </svg>
  );
}
