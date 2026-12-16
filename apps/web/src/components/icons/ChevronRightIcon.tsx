import { Icon, type IconProps } from './Icon';

/** Mũi tên nhỏ sang phải (mở một mục). */
export function ChevronRightIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="m9 6 6 6-6 6" />
    </Icon>
  );
}
