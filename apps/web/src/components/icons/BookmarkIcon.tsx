import { Icon, type IconProps } from './Icon';

/** Dải đánh dấu trang (mục Sổ địa điểm, nút Lưu). `filled`: nơi đã lưu. */
export function BookmarkIcon({ filled = false, ...props }: IconProps & { filled?: boolean }) {
  return (
    <Icon {...props}>
      <path d="M6.5 3.5h11v17L12 16.5l-5.5 4z" fill={filled ? 'currentColor' : 'none'} />
    </Icon>
  );
}
