import { Be_Vietnam_Pro, Inter, Lora } from 'next/font/google';

/** Font của khu quản trị: chữ giao diện gọn, số đều cột (`tabular-nums`); đủ dấu tiếng Việt. */
export const inter = Inter({
  subsets: ['latin', 'vietnamese'],
  weight: ['400', '500', '600', '700'],
  display: 'swap',
});

/** Font của bản thiết kế UI; đủ dấu tiếng Việt. 200 và 300 cho tiêu đề lớn nét mảnh của trang chủ. */
export const beVietnamPro = Be_Vietnam_Pro({
  subsets: ['latin', 'vietnamese'],
  weight: ['200', '300', '400', '500', '600', '700'],
  display: 'swap',
});

/** Chữ tiêu đề kiểu serif nghiêng của banner Khám phá; đủ dấu tiếng Việt. */
export const lora = Lora({
  subsets: ['latin', 'vietnamese'],
  weight: ['700'],
  style: ['italic'],
  display: 'swap',
});
