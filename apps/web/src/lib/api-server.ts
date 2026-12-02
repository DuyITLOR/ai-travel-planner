import { ApiProblem, apiCall as call } from '@/lib/api';
import { supabaseServer } from '@/lib/supabase/server';

// Gọi api Rust thay mặt người đang đăng nhập. Chỉ chạy trên server (đọc cookie phiên qua
// next/headers), nên tách khỏi `lib/api.ts`, file mà Client Component cũng import được.

export { ApiProblem };

type Schema<T> = { parse: (value: unknown) => T };

async function accessToken(): Promise<string | null> {
  const supabase = await supabaseServer();
  const { data } = await supabase.auth.getSession();
  return data.session?.access_token ?? null;
}

/**
 * Một request tới api, kèm access token của phiên Supabase (api tự kiểm tra token).
 * Response được parse bằng `schema`; `null` cho endpoint trả 204. Lỗi thành `ApiProblem`.
 */
export async function apiCall<T>(
  method: string,
  path: string,
  schema: Schema<T>,
  body?: unknown,
): Promise<T>;
export async function apiCall(
  method: string,
  path: string,
  schema: null,
  body?: unknown,
): Promise<void>;
export async function apiCall<T>(
  method: string,
  path: string,
  schema: Schema<T> | null,
  body?: unknown,
): Promise<T | void> {
  const token = await accessToken();
  if (!schema) return call(method, path, null, { token, body });
  return call(method, path, schema, { token, body });
}
