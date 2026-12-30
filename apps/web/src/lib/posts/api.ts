import { DeletedPost, Feed, MentionedPlaces, Post, PostComment, Profile } from '@atp/shared';
import { cache } from 'react';
import { ApiProblem, apiCall as call } from '@/lib/api-server';
import type { FeedFilter } from './feed';

// Bài đăng đi qua api Rust (docs/contract/posts.md). Chỉ chạy trên server: `apiCall` gửi kèm
// access token của phiên Supabase, api tự kiểm tra token.

export { ApiProblem };

function send(method: string, path: string): Promise<void> {
  return call(method, path, null);
}

export function fetchFeed(filter: FeedFilter, before?: string) {
  const q = new URLSearchParams();
  if (filter !== 'all') q.set('filter', filter);
  if (before) q.set('before', before);
  const qs = q.toString();
  return call('GET', `/posts${qs ? `?${qs}` : ''}`, Feed);
}

/** `cache`: layout (thẻ tài khoản) và page gọi trong cùng request chỉ tốn một lần gọi api. */
export const fetchMe = cache(() => call('GET', '/me', Profile));

export async function fetchMentionedPlaces(limit = 5) {
  return (await call('GET', `/posts/mentioned-places?limit=${limit}`, MentionedPlaces)).places;
}

/** Sửa hồ sơ của người gọi (mục 4.9); trường thiếu thì giữ nguyên. */
export function updateMeApi(input: {
  displayName?: string;
  bio?: string | null;
  avatarPath?: string | null;
}) {
  return call('PATCH', '/me', Profile, input);
}

export function createPostApi(input: {
  body: string;
  kind: 'moment' | 'promo';
  placeId: string | null;
  imagePaths: string[];
  /** Các nơi đã check-in, theo thứ tự đi (chia sẻ hành trình). */
  journeyPlaceIds?: string[];
}) {
  return call('POST', '/posts', Post, input);
}

/** Đường dẫn mọi ảnh của bài vừa xoá, để xoá khỏi Storage. */
export async function deletePostApi(postId: string) {
  return (await call('DELETE', `/posts/${postId}`, DeletedPost)).imagePaths;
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
