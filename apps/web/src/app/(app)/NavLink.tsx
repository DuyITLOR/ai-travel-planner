'use client';

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import type { ReactNode } from 'react';

/** Link điều hướng, tự gắn `aria-current="page"` khi đang ở trang đó hoặc trang con. */
export function NavLink({
  href,
  match = [],
  exclude = [],
  className,
  children,
}: {
  href: string;
  /** Tiền tố khác cũng tính là "đang ở đây" (vd. /places thuộc mục Khám phá). */
  match?: string[];
  /** Tiền tố thuộc mục khác dù nằm dưới `href` (vd. /trips/new là chat của Lịch trình, không phải Nhóm). */
  exclude?: string[];
  className?: string;
  children: ReactNode;
}) {
  const pathname = usePathname();
  const under = (p: string) => pathname === p || pathname.startsWith(`${p}/`);
  const active = [href, ...match].some(under) && !exclude.some(under);
  return (
    <Link href={href} className={className} aria-current={active ? 'page' : undefined}>
      {children}
    </Link>
  );
}
