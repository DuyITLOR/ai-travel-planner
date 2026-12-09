import { Icon, type IconProps } from './Icon';

/** Phễu lọc (nút Lọc). */
export function FilterIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M4 5h16l-6.2 7.4V19l-3.6-1.8v-4.8z" />
    </Icon>
  );
}
