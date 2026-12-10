import { NextResponse, type NextRequest } from 'next/server';
import { publicUrl } from '@/lib/auth/public-url';
import { SIGN_IN_PATH, safeNextPath } from '@/lib/auth/routes';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { supabaseServer } from '@/lib/supabase/server';

/**
 * Supabase chuyển người dùng về đây sau khi đăng nhập Google hoặc bấm link xác nhận email,
 * kèm `code` (PKCE). Đổi code lấy phiên, ghi cookie, rồi về trang `next`.
 */
export async function GET(request: NextRequest) {
  const { searchParams } = request.nextUrl;
  const next = safeNextPath(searchParams.get('next'));
  const code = searchParams.get('code');

  const fail = (reason: string) =>
    NextResponse.redirect(
      publicUrl(request, SIGN_IN_PATH, new URLSearchParams({ error: reason }).toString()),
    );

  // Người dùng huỷ ở màn Google, hoặc link hết hạn.
  if (searchParams.get('error')) return fail(searchParams.get('error_code') ?? 'oauth_failed');
  if (!code || !isSupabaseConfigured) return fail('oauth_failed');

  const supabase = await supabaseServer();
  const { error } = await supabase.auth.exchangeCodeForSession(code);
  if (error) return fail(error.code ?? 'oauth_failed');

  const [pathname, query = ''] = next.split('?');
  return NextResponse.redirect(publicUrl(request, pathname ?? '/', query));
}
