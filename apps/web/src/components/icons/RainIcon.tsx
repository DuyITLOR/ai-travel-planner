import { Icon, type IconProps } from './Icon';

/** Mưa: mây và giọt mưa. */
export function RainIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        data-part="cloud"
        d="M7 15h10.2a3.8 3.8 0 0 0 .5-7.6 5.4 5.4 0 0 0-10.4 1.4A3.1 3.1 0 0 0 7 15Z"
      />
      <path data-part="drop" d="M8.5 18l-1 2.5M12.5 18l-1 2.5M16.5 18l-1 2.5" />
    </Icon>
  );
}
