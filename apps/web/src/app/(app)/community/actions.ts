'use server';

import { CommentInput, PostInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import {
  addCommentApi,
  ApiProblem,
  createPostApi,
  deleteCommentApi,
  deletePostApi,
  setLikeApi,
} from '@/lib/posts/api';
import { isOwnImagePath, isUuid, POST_IMAGE_BUCKET } from '@/lib/posts/image';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { supabaseServer } from '@/lib/supabase/server';

// Mọi thao tác ghi đi qua api Rust (docs/contract/posts.md). Supabase chỉ còn dùng để biết
// ai đang đăng nhập và để xoá ảnh trong Storage (ảnh không đi qua api).

export type ActionState = { error?: string; ok?: boolean; at?: number };

const FEED = '/community';
const SIGN_IN_FIRST: ActionState = { error: 'Đăng nhập để dùng tính năng này.' };

async function signedIn() {
  if (!isSupabaseConfigured) return null;
  const supabase = await supabaseServer();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  return user ? { supabase, user } : null;
}

function log(step: string, error: unknown) {
  const what = error instanceof Error ? error.message : String(error);
  console.warn(`[posts] ${step} failed: ${what}`);
}

type Supabase = Awaited<ReturnType<typeof supabaseServer>>;

async function removeImage(supabase: Supabase, path: string) {
  const { error } = await supabase.storage.from(POST_IMAGE_BUCKET).remove([path]);
  if (error) log(`remove image ${path}`, error);
}

/** Câu tiếng Việt cho lỗi api khi đăng bài. */
function postError(e: unknown): string {
  if (!(e instanceof ApiProblem)) return 'Không đăng được bài. Thử lại sau.';
  if (e.slug === 'unauthenticated') return SIGN_IN_FIRST.error!;
  if (e.slug === 'not-verified-business') {
    return 'Chỉ tài khoản doanh nghiệp đã duyệt mới đăng được bài quảng bá.';
  }
  if (e.slug === 'validation' && e.pointers.includes('/placeId')) return 'Địa điểm không hợp lệ.';
  if (e.slug === 'validation' && e.pointers.includes('/imagePath')) {
    return 'Ảnh không hợp lệ. Chọn lại ảnh rồi thử lại.';
  }
  return 'Không đăng được bài. Thử lại sau.';
}

/**
 * Ảnh đã được trình duyệt tải thẳng lên Storage (RLS chỉ cho ghi vào "<user id>/"), nên
 * request này chỉ mang đường dẫn ảnh: không vướng giới hạn body của Vercel hay của api.
 */
export async function createPost(_prev: ActionState, form: FormData): Promise<ActionState> {
  const session = await signedIn();
  if (!session) return SIGN_IN_FIRST;
  const { supabase, user } = session;

  const rawImage = form.get('imagePath');
  const imagePath = typeof rawImage === 'string' && rawImage !== '' ? rawImage : null;
  if (imagePath && !isOwnImagePath(user.id, imagePath)) {
    return { error: 'Ảnh không hợp lệ. Chọn lại ảnh rồi thử lại.' };
  }

  // Kiểm tra trước để báo lỗi bằng tiếng Việt; api kiểm tra lại cùng luật.
  const parsed = PostInput.safeParse({
    body: form.get('body') ?? '',
    kind: form.get('kind') || 'moment',
    placeId: form.get('placeId') || null,
  });
  if (!parsed.success) {
    if (imagePath) await removeImage(supabase, imagePath);
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.body?.[0] ?? fe.placeId?.[0] ?? fe.kind?.[0] ?? 'Bài đăng không hợp lệ.' };
  }

  try {
    await createPostApi({ ...parsed.data, imagePath });
  } catch (e) {
    log('create post', e);
    // Không để ảnh mồ côi khi ghi bài thất bại.
    if (imagePath) await removeImage(supabase, imagePath);
    return { error: postError(e) };
  }

  revalidatePath(FEED);
  return { ok: true, at: Date.now() };
}

export async function toggleLike(form: FormData): Promise<void> {
  if (!(await signedIn())) return;
  const postId = String(form.get('postId') ?? '');
  if (!isUuid(postId)) return;
  // `liked` là trạng thái trước khi bấm. Cả hai chiều đều idempotent ở api.
  const liked = form.get('liked') === '1';
  try {
    await setLikeApi(postId, !liked);
  } catch (e) {
    log('like', e);
  }
  revalidatePath(FEED);
}

export async function addComment(_prev: ActionState, form: FormData): Promise<ActionState> {
  if (!(await signedIn())) return SIGN_IN_FIRST;

  const parsed = CommentInput.safeParse({ postId: form.get('postId'), body: form.get('body') });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.body?.[0] ?? fe.postId?.[0] ?? 'Bình luận không hợp lệ.' };
  }

  try {
    await addCommentApi(parsed.data.postId, parsed.data.body);
  } catch (e) {
    log('comment', e);
    if (e instanceof ApiProblem && e.slug === 'post-not-found') {
      return { error: 'Bài đăng này không còn nữa.' };
    }
    return { error: 'Không gửi được bình luận. Thử lại sau.' };
  }
  revalidatePath(FEED);
  return { ok: true, at: Date.now() };
}

export async function deletePost(form: FormData): Promise<void> {
  const session = await signedIn();
  if (!session) return;
  const postId = String(form.get('postId') ?? '');
  if (!isUuid(postId)) return;

  let imagePath: string | null;
  try {
    // api chỉ xoá bài của chính mình và trả lại đường dẫn ảnh của đúng bài đó.
    imagePath = await deletePostApi(postId);
  } catch (e) {
    log('delete post', e);
    return;
  }
  if (imagePath) await removeImage(session.supabase, imagePath);
  revalidatePath(FEED);
}

export async function deleteComment(form: FormData): Promise<void> {
  if (!(await signedIn())) return;
  const commentId = String(form.get('commentId') ?? '');
  if (!isUuid(commentId)) return;
  try {
    await deleteCommentApi(commentId);
  } catch (e) {
    log('delete comment', e);
  }
  revalidatePath(FEED);
}
