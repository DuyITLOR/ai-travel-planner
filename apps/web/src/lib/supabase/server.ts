import { createServerClient } from '@supabase/ssr';
import type { SupabaseClient, User } from '@supabase/supabase-js';
import { cookies } from 'next/headers';
import { cache } from 'react';
import {
  SUPABASE_ANON_KEY,
  SUPABASE_URL,
  assertSupabaseConfigured,
  isSupabaseConfigured,
} from './config';

/**
 * Client cho Server Component, Server Action và Route Handler.
 * Tạo mới cho mỗi request, không dùng lại giữa các request.
 */
export async function supabaseServer(): Promise<SupabaseClient> {
  assertSupabaseConfigured();
  const cookieStore = await cookies();

  return createServerClient(SUPABASE_URL, SUPABASE_ANON_KEY, {
    cookies: {
      getAll: () => cookieStore.getAll(),
      setAll(cookiesToSet) {
        try {
          for (const { name, value, options } of cookiesToSet) {
            cookieStore.set(name, value, options);
          }
        } catch {
          // Server Component không ghi được cookie; middleware đã làm mới phiên rồi.
        }
      },
    },
  });
}

/** Phần của người dùng mà app cần, lấy từ token phiên. */
export type SessionUser = Pick<User, 'id' | 'email' | 'user_metadata'>;

/**
 * Người dùng hiện tại, hoặc null. `getClaims` kiểm chữ ký token bằng khoá công khai (JWKS,
 * có cache) nên không gọi Supabase Auth mỗi lần như `getUser` (mỗi lần ~300 ms tới Sydney).
 * `cache`: layout và page trong cùng một request dùng chung một kết quả.
 */
export const currentUser = cache(async (): Promise<SessionUser | null> => {
  if (!isSupabaseConfigured) return null;
  const supabase = await supabaseServer();
  const { data } = await supabase.auth.getClaims();
  const claims = data?.claims;
  if (!claims?.sub) return null;
  return {
    id: claims.sub,
    email: typeof claims.email === 'string' ? claims.email : undefined,
    user_metadata: (claims.user_metadata as User['user_metadata'] | undefined) ?? {},
  };
});
