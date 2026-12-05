import { DeletedPost, Feed, MentionedPlaces, Post, PostComment, Profile } from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseServer } from '@/lib/supabase/server';
import type { FeedFilter } from './feed';

// Bài đăng đi qua api Rust (docs/contract/posts.md). Chỉ chạy trên server (đọc cookie phiên qua
// next/headers): gửi kèm access token của phiên Supabase, api tự kiểm tra token.

export { ApiProblem } from '@/lib/api';

async function accessToken(): Promise<string | null> {
  const supabase = await supabaseServer();
  const { data } = await supabase.auth.getSession();
  return data.session?.access_token ?? null;
}

async function call<T>(
  method: string,
  path: string,
  schema: { parse: (value: unknown) => T },
  body?: unknown,
): Promise<T> {
  return apiCall(method, path, schema, { token: await accessToken(), body });
}

async function send(method: string, path: string): Promise<void> {
  return apiCall(method, path, null, { token: await accessToken() });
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
  return send(liked ? 'PUT' : 'DELETE', `/posts/${postId}/like`);
}

export function addCommentApi(postId: string, body: string) {
  return call('POST', `/posts/${postId}/comments`, PostComment, { body });
}

export function deleteCommentApi(commentId: string) {
  return send('DELETE', `/comments/${commentId}`);
}
