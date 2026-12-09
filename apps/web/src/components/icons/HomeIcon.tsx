import { Icon, type IconProps } from './Icon';

/** Ngôi nhà (mục Khám phá). */
export function HomeIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M3 11 12 4l9 7" />
      <path d="M5 10v10h5v-6h4v6h5V10" />
    </Icon>
  );
}
