'use server';

import { type Profile, ProfileUpdateInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { ApiProblem, fetchMe, updateMeApi } from '@/lib/posts/api';
import { AVATAR_BUCKET, isOwnImagePath } from '@/lib/posts/image';
import { supabaseServer } from '@/lib/supabase/server';

// Tên, giới thiệu, ảnh đại diện lưu qua `PATCH /me` (docs/contract/posts.md, mục 4.9). Ảnh đã
// được trình duyệt tải thẳng lên bucket `avatars` (RLS chỉ cho ghi vào "<user id>/"), nên action
// này chỉ nhận đường dẫn. Supabase ở đây chỉ để biết ai đang đăng nhập và xoá ảnh cũ.

export type AvatarChange = { kind: 'keep' } | { kind: 'remove' } | { kind: 'set'; path: string };

export type IdentityInput = { displayName: string; bio: string | null; avatar: AvatarChange };

export type IdentityResult = { ok: true; profile: Profile } | { ok: false; error: string };

function log(step: string, error: unknown) {
  const what = error instanceof Error ? error.message : String(error);
  console.warn(`[profile] ${step} failed: ${what}`);
}

function identityError(e: unknown): string {
  if (e instanceof ApiProblem) {
    if (e.slug === 'unauthenticated') return 'Phiên đăng nhập đã hết. Đăng nhập lại rồi lưu.';
    if (e.slug === 'profile-not-found') {
      return 'Tài khoản chưa có hồ sơ người dùng. Đăng xuất rồi đăng nhập lại.';
    }
    if (e.slug === 'validation' && e.pointers.includes('/displayName')) {
      return 'Tên hiển thị cần 1–40 ký tự.';
    }
    if (e.slug === 'validation' && e.pointers.includes('/bio'))
      return 'Giới thiệu tối đa 160 ký tự.';
    if (e.slug === 'validation' && e.pointers.includes('/avatarPath')) {
      return 'Ảnh đại diện không hợp lệ. Chọn lại ảnh.';
    }
  }
  return 'Không lưu được thông tin cá nhân. Thử lại sau.';
}

export async function saveIdentity(input: IdentityInput): Promise<IdentityResult> {
  const supabase = await supabaseServer();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) return { ok: false, error: 'Đăng nhập để lưu hồ sơ.' };

  const newPath = input.avatar.kind === 'set' ? input.avatar.path : null;
  const dropUpload = async () => {
    if (!newPath) return;
    const { error } = await supabase.storage.from(AVATAR_BUCKET).remove([newPath]);
    if (error) log(`remove avatar ${newPath}`, error);
  };

  if (newPath && !isOwnImagePath(user.id, newPath)) {
    return { ok: false, error: 'Ảnh đại diện không hợp lệ. Chọn lại ảnh.' };
  }

  // Kiểm tra trước để báo lỗi bằng tiếng Việt; api kiểm tra lại cùng luật.
  const parsed = ProfileUpdateInput.safeParse({ displayName: input.displayName, bio: input.bio });
  if (!parsed.success) {
    await dropUpload();
    const fe = parsed.error.flatten().fieldErrors;
    return { ok: false, error: fe.displayName?.[0] ?? fe.bio?.[0] ?? 'Thông tin không hợp lệ.' };
  }

  // Ảnh cũ để xoá khỏi Storage sau khi đổi thành công.
  const before = input.avatar.kind === 'keep' ? null : await fetchMe().catch(() => null);

  let profile: Profile;
  try {
    profile = await updateMeApi({
      ...parsed.data,
      ...(input.avatar.kind === 'keep' ? {} : { avatarPath: newPath }),
    });
  } catch (e) {
    log('update profile', e);
    await dropUpload();
    return { ok: false, error: identityError(e) };
  }

  const old = before?.avatarPath;
  if (old && old !== profile.avatarPath && isOwnImagePath(user.id, old)) {
    const { error } = await supabase.storage.from(AVATAR_BUCKET).remove([old]);
    if (error) log(`remove old avatar ${old}`, error);
  }

  // Tên và ảnh hiện ở header của mọi trang và trên bảng tin.
  revalidatePath('/', 'layout');
  return { ok: true, profile };
}
