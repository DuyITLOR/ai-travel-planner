import { Be_Vietnam_Pro, Lora } from 'next/font/google';

/** Font của bản thiết kế UI; đủ dấu tiếng Việt. */
export const beVietnamPro = Be_Vietnam_Pro({
  subsets: ['latin', 'vietnamese'],
  weight: ['400', '500', '600', '700'],
  display: 'swap',
});

/** Chữ tiêu đề kiểu serif nghiêng của banner Khám phá; đủ dấu tiếng Việt. */
export const lora = Lora({
  subsets: ['latin', 'vietnamese'],
  weight: ['700'],
  style: ['italic'],
  display: 'swap',
});
