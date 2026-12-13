import { Icon, type IconProps } from './Icon';

/** Cờ của trưởng đoàn (mục Nhóm đi chơi). */
export function FlagIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M5 21V4" />
      <path d="M5 4h11l-2 4 2 4H5" />
    </Icon>
  );
}
