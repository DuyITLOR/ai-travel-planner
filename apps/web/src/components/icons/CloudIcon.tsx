import { Icon, type IconProps } from './Icon';

/** Nhiều mây. Đám mây có `data-part="cloud"` để CSS tô nền. */
export function CloudIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        data-part="cloud"
        d="M7 18.5h10.2a3.8 3.8 0 0 0 .5-7.6 5.4 5.4 0 0 0-10.4 1.4A3.1 3.1 0 0 0 7 18.5Z"
      />
    </Icon>
  );
}
