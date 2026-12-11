'use client';

import { type ReactNode, createContext, useCallback, useContext, useState } from 'react';
import { SIDEBAR_COOKIE, type SidebarState } from '@/lib/ui/sidebar';

type SidebarContextValue = { collapsed: boolean; toggle: () => void };

const SidebarContext = createContext<SidebarContextValue | null>(null);

/** Một năm: tuỳ chọn giao diện, không phải phiên đăng nhập. */
const COOKIE_MAX_AGE = 60 * 60 * 24 * 365;

/** Khung app: giữ trạng thái thu gọn của thanh bên và gắn nó lên `data-sidebar` để CSS đổi bố cục. */
export function AppShell({
  initial,
  className,
  children,
}: {
  initial: SidebarState;
  className: string;
  children: ReactNode;
}) {
  const [collapsed, setCollapsed] = useState(initial === 'collapsed');

  const toggle = useCallback(() => {
    setCollapsed((was) => {
      const next: SidebarState = was ? 'expanded' : 'collapsed';
      document.cookie = `${SIDEBAR_COOKIE}=${next}; path=/; max-age=${COOKIE_MAX_AGE}; samesite=lax`;
      return !was;
    });
  }, []);

  return (
    <SidebarContext.Provider value={{ collapsed, toggle }}>
      <div className={className} data-sidebar={collapsed ? 'collapsed' : 'expanded'}>
        {children}
      </div>
    </SidebarContext.Provider>
  );
}

export function useSidebar(): SidebarContextValue {
  const value = useContext(SidebarContext);
  if (!value) throw new Error('useSidebar must be used inside AppShell');
  return value;
}
