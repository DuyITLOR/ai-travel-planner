import { Icon, type IconProps } from './Icon';

/** Mũi tên lên (nút gửi tin). */
export function ArrowUpIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M12 19V5M6 11l6-6 6 6" />
    </Icon>
  );
}
