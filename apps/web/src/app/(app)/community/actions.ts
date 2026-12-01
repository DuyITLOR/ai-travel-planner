'use server';

import { CommentInput, PostInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { isOwnImagePath, isUuid, POST_IMAGE_BUCKET } from '@/lib/posts/image';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { supabaseServer } from '@/lib/supabase/server';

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

function log(step: string, error: { code?: string; message: string }) {
  console.warn(`[posts] ${step} failed: code=${error.code} ${error.message}`);
}

type Supabase = Awaited<ReturnType<typeof supabaseServer>>;

async function removeImage(supabase: Supabase, path: string) {
  const { error } = await supabase.storage.from(POST_IMAGE_BUCKET).remove([path]);
  if (error) log(`remove image ${path}`, error);
}

/**
 * Ảnh đã được trình duyệt tải thẳng lên Storage (RLS chỉ cho ghi vào "<user id>/"), nên
 * request này chỉ mang đường dẫn ảnh: không vướng giới hạn body 4,5 MB của Vercel.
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

  const { error } = await supabase.from('posts').insert({
    author_id: user.id,
    kind: parsed.data.kind,
    body: parsed.data.body,
    place_id: parsed.data.placeId,
    image_path: imagePath,
  });
  if (error) {
    log('insert post', error);
    // Không để ảnh mồ côi khi ghi bài thất bại.
    if (imagePath) await removeImage(supabase, imagePath);
    // 42501 = RLS từ chối: chỉ xảy ra khi tài khoản chưa duyệt mà chọn "Quảng bá".
    return {
      error:
        error.code === '42501'
          ? 'Chỉ tài khoản doanh nghiệp đã duyệt mới đăng được bài quảng bá.'
          : 'Không đăng được bài. Thử lại sau.',
    };
  }

  revalidatePath(FEED);
  return { ok: true, at: Date.now() };
}

export async function toggleLike(form: FormData): Promise<void> {
  const session = await signedIn();
  if (!session) return;
  const { supabase, user } = session;
  const postId = String(form.get('postId') ?? '');
  if (!isUuid(postId)) return;
  const liked = form.get('liked') === '1';

  const { error } = liked
    ? await supabase.from('post_likes').delete().eq('post_id', postId).eq('user_id', user.id)
    : await supabase.from('post_likes').insert({ post_id: postId, user_id: user.id });
  // 23505 = đã like rồi (bấm hai lần): bỏ qua.
  if (error && error.code !== '23505') log('like', error);
  revalidatePath(FEED);
}

export async function addComment(_prev: ActionState, form: FormData): Promise<ActionState> {
  const session = await signedIn();
  if (!session) return SIGN_IN_FIRST;
  const { supabase, user } = session;

  const parsed = CommentInput.safeParse({ postId: form.get('postId'), body: form.get('body') });
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { error: fe.body?.[0] ?? fe.postId?.[0] ?? 'Bình luận không hợp lệ.' };
  }

  const { error } = await supabase.from('post_comments').insert({
    post_id: parsed.data.postId,
    author_id: user.id,
    body: parsed.data.body,
  });
  if (error) {
    log('comment', error);
    return { error: 'Không gửi được bình luận. Thử lại sau.' };
  }
  revalidatePath(FEED);
  return { ok: true, at: Date.now() };
}

export async function deletePost(form: FormData): Promise<void> {
  const session = await signedIn();
  if (!session) return;
  const { supabase } = session;
  const postId = String(form.get('postId') ?? '');
  if (!isUuid(postId)) return;

  // RLS chỉ cho xoá bài của chính mình; lấy image_path từ dòng thật sự bị xoá.
  const { data, error } = await supabase
    .from('posts')
    .delete()
    .eq('id', postId)
    .select('image_path')
    .maybeSingle();
  if (error) {
    log('delete post', error);
    return;
  }
  if (data?.image_path) await removeImage(supabase, data.image_path);
  revalidatePath(FEED);
}

export async function deleteComment(form: FormData): Promise<void> {
  const session = await signedIn();
  if (!session) return;
  const commentId = String(form.get('commentId') ?? '');
  if (!isUuid(commentId)) return;
  const { error } = await session.supabase.from('post_comments').delete().eq('id', commentId);
  if (error) log('delete comment', error);
  revalidatePath(FEED);
}
