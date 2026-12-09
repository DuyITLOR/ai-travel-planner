import { Icon, type IconProps } from './Icon';

/** Mũi tên mở danh sách chọn. */
export function ChevronDownIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="m6 9 6 6 6-6" />
    </Icon>
  );
}
