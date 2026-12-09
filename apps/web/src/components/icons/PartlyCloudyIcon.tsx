import { Icon, type IconProps } from './Icon';

/** Nắng xen mây. */
export function PartlyCloudyIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <g data-part="sun">
        <circle cx="15.5" cy="8.5" r="3.2" />
        <path d="M15.5 2.5v1.3M21.5 8.5h-1.3M19.7 4.3l-.9.9M11.3 4.3l.9.9" />
      </g>
      <path
        data-part="cloud"
        d="M6.5 20h9a3.4 3.4 0 0 0 .4-6.8 4.8 4.8 0 0 0-9.3 1.3A2.8 2.8 0 0 0 6.5 20Z"
      />
    </Icon>
  );
}
