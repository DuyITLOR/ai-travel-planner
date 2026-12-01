import { z } from 'zod';

/** Độ dài tối thiểu của mật khẩu; khớp `minimum_password_length` trong supabase/config.toml. */
export const PASSWORD_MIN_LENGTH = 8;

const email = z
  .string()
  .trim()
  .min(1, 'Nhập email.')
  .email('Email không hợp lệ.')
  .transform((v) => v.toLowerCase());

/** Form đăng nhập: chỉ kiểm tra có nhập, độ dài để Supabase quyết định. */
export const SignInInput = z.object({
  email,
  password: z.string().min(1, 'Nhập mật khẩu.'),
});
export type SignInInput = z.infer<typeof SignInInput>;

/** Độ dài tối đa của tên hiển thị; khớp ràng buộc của bảng profiles. */
export const DISPLAY_NAME_MAX = 40;

/** Form đăng ký: mật khẩu phải đủ độ dài tối thiểu; tên hiển thị không bắt buộc. */
export const SignUpInput = z.object({
  email,
  password: z
    .string()
    .min(PASSWORD_MIN_LENGTH, `Mật khẩu cần ít nhất ${PASSWORD_MIN_LENGTH} ký tự.`)
    .max(72, 'Mật khẩu tối đa 72 ký tự.'),
  // Để trống thì hồ sơ mang tên "Thành viên" (trigger tạo profile trên database).
  displayName: z
    .string()
    .trim()
    .max(DISPLAY_NAME_MAX, `Tên hiển thị tối đa ${DISPLAY_NAME_MAX} ký tự.`)
    .optional()
    .transform((v) => (v ? v : undefined)),
});
export type SignUpInput = z.infer<typeof SignUpInput>;
