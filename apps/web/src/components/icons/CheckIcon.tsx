import { Icon, type IconProps } from './Icon';

/** Dấu tích (đã xong). */
export function CheckIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="m5 12.5 4.5 4.5L19 7.5" />
    </Icon>
  );
}
