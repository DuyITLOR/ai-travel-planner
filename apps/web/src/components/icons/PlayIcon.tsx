import { Icon, type IconProps } from './Icon';

/** Tam giác phát (xem lại hành trình). */
export function PlayIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M7 4.5v15l12-7.5z" />
    </Icon>
  );
}
