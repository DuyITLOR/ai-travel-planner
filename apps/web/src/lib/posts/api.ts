import { DeletedPost, Feed, MentionedPlaces, Post, PostComment, Profile } from '@atp/shared';
import { API_URL } from '@/lib/api';
import { supabaseServer } from '@/lib/supabase/server';
import type { FeedFilter } from './feed';

// Bài đăng đi qua api Rust (docs/contract/posts.md). Chỉ chạy trên server (đọc cookie phiên qua
// next/headers): gửi kèm access token của phiên Supabase, api tự kiểm tra token.

/** Lỗi api trả về (RFC 9457): `slug` là phần cuối của `type`, `pointers` là các trường sai. */
export class ApiProblem extends Error {
  constructor(
    readonly status: number,
    readonly slug: string,
    readonly pointers: string[] = [],
  ) {
    super(`api ${status} ${slug}`);
  }
}

async function accessToken(): Promise<string | null> {
  const supabase = await supabaseServer();
  const { data } = await supabase.auth.getSession();
  return data.session?.access_token ?? null;
}

async function call<T>(
  method: string,
  path: string,
  schema: { parse: (value: unknown) => T } | null,
  body?: unknown,
): Promise<T> {
  const token = await accessToken();
  const headers: Record<string, string> = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) headers['content-type'] = 'application/json';

  const res = await fetch(`${API_URL}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: 'no-store',
  });
  if (!res.ok) {
    const problem = (await res.json().catch(() => ({}))) as {
      type?: string;
      errors?: { pointer?: string }[];
    };
    const slug = problem.type?.split('/').pop() ?? 'unknown';
    const pointers = (problem.errors ?? []).flatMap((e) => (e.pointer ? [e.pointer] : []));
    throw new ApiProblem(res.status, slug, pointers);
  }
  if (!schema) return undefined as T;
  return schema.parse(await res.json());
}

export function fetchFeed(filter: FeedFilter, before?: string) {
  const q = new URLSearchParams();
  if (filter !== 'all') q.set('filter', filter);
  if (before) q.set('before', before);
  const qs = q.toString();
  return call('GET', `/posts${qs ? `?${qs}` : ''}`, Feed);
}

export function fetchMe() {
  return call('GET', '/me', Profile);
}

export async function fetchMentionedPlaces(limit = 5) {
  return (await call('GET', `/posts/mentioned-places?limit=${limit}`, MentionedPlaces)).places;
}

export function createPostApi(input: {
  body: string;
  kind: 'moment' | 'promo';
  placeId: string | null;
  imagePath: string | null;
}) {
  return call('POST', '/posts', Post, input);
}

export async function deletePostApi(postId: string) {
  return (await call('DELETE', `/posts/${postId}`, DeletedPost)).imagePath;
}

export function setLikeApi(postId: string, liked: boolean) {
  return call(liked ? 'PUT' : 'DELETE', `/posts/${postId}/like`, null);
}

export function addCommentApi(postId: string, body: string) {
  return call('POST', `/posts/${postId}/comments`, PostComment, { body });
}

export function deleteCommentApi(commentId: string) {
  return call('DELETE', `/comments/${commentId}`, null);
}
