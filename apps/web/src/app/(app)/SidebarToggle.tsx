'use client';

import { SidebarIcon } from '@/components/icons/SidebarIcon';
import { useSidebar } from './AppShell';

/** Nút đóng/mở thanh bên, cạnh logo. Chỉ hiện trên màn rộng (màn hẹp thanh bên nằm ngang). */
export function SidebarToggle({ className }: { className?: string }) {
  const { collapsed, toggle } = useSidebar();
  const label = collapsed ? 'Mở thanh bên' : 'Thu gọn thanh bên';
  return (
    <button
      type="button"
      className={className}
      onClick={toggle}
      aria-label={label}
      aria-expanded={!collapsed}
      aria-controls="app-sidebar"
      title={label}
    >
      <SidebarIcon size={22} />
    </button>
  );
}
