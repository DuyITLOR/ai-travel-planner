import { Icon, type IconProps } from './Icon';

/** Dấu cộng (tạo mới). */
export function PlusIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M12 5v14M5 12h14" />
    </Icon>
  );
}
