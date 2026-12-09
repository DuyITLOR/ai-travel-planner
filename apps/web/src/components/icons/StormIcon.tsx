import { Icon, type IconProps } from './Icon';

/** Dông: mây và tia sét. */
export function StormIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        data-part="cloud"
        d="M7 15h10.2a3.8 3.8 0 0 0 .5-7.6 5.4 5.4 0 0 0-10.4 1.4A3.1 3.1 0 0 0 7 15Z"
      />
      <path data-part="bolt" d="M12.5 15.5 10 19h3l-1.5 3" />
    </Icon>
  );
}
