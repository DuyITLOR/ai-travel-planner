'use client';

import Link, { useLinkStatus } from 'next/link';
import { COMPANIONS_PATH } from '@/lib/auth/routes';

function Label({ text }: { text: string }) {
  const { pending } = useLinkStatus();
  return <span role="status">{pending ? 'Đang tải gợi ý…' : text}</span>;
}

/**
 * Link từ tìm kiếm về gợi ý. Gợi ý có thể chờ model tới 15 giây và trang cũ vẫn hiện trong lúc đó,
 * nên chữ của link báo ngay là đang tải.
 */
export function SuggestionsLink({
  text,
  className,
  onNavigate,
}: {
  text: string;
  className?: string;
  onNavigate?: () => void;
}) {
  return (
    <Link href={COMPANIONS_PATH} prefetch={false} className={className} onNavigate={onNavigate}>
      <Label text={text} />
    </Link>
  );
}
