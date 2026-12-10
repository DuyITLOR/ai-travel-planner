import { Icon, type IconProps } from './Icon';

/** Khung có cột trái (nút đóng/mở thanh bên). */
export function SidebarIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2.5" />
      <path d="M9.5 4.5v15" />
    </Icon>
  );
}
