import type { NextRequest } from 'next/server';

/**
 * URL trên host mà trình duyệt đang dùng, để route handler redirect về đúng chỗ.
 *
 * `request.nextUrl` trong bản build standalone mang host nội bộ của server
 * (`0.0.0.0:3000`), không phải domain sau reverse proxy. Vì vậy lấy host từ
 * `x-forwarded-host` / `host` mà proxy chuyển tiếp; chạy local thì đó là `localhost:3000`.
 */
export function publicUrl(request: NextRequest, pathname: string, search = ''): URL {
  const host = firstValue(request.headers.get('x-forwarded-host')) ?? request.headers.get('host');
  const proto =
    firstValue(request.headers.get('x-forwarded-proto')) ??
    request.nextUrl.protocol.replace(/:$/, '');
  const url = host ? new URL(`${proto}://${host}`) : request.nextUrl.clone();
  url.pathname = pathname;
  url.search = search;
  url.hash = '';
  return url;
}

function firstValue(header: string | null): string | null {
  const v = header?.split(',')[0]?.trim();
  return v ? v : null;
}
