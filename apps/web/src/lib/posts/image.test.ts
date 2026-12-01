import { describe, expect, it } from 'vitest';
import { checkPostImage, isOwnImagePath, isUuid, newImagePath, postImageUrl } from './image';

const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const OTHER = '0b7e1d2c-1111-4222-8333-944455556666';

describe('checkPostImage', () => {
  it('nhận JPG, PNG, WebP tới 5 MB', () => {
    expect(checkPostImage({ type: 'image/jpeg', size: 1000 })).toEqual({ ok: true, ext: 'jpg' });
    expect(checkPostImage({ type: 'image/webp', size: 5 * 1024 * 1024 })).toEqual({
      ok: true,
      ext: 'webp',
    });
  });

  it('từ chối loại khác và ảnh quá lớn', () => {
    expect(checkPostImage({ type: 'image/gif', size: 10 })).toMatchObject({ ok: false });
    expect(checkPostImage({ type: 'image/svg+xml', size: 10 })).toMatchObject({ ok: false });
    expect(checkPostImage({ type: 'image/png', size: 5 * 1024 * 1024 + 1 })).toEqual({
      ok: false,
      error: 'Ảnh tối đa 5 MB.',
    });
  });
});

describe('đường dẫn ảnh', () => {
  it('ảnh mới nằm trong thư mục của người dùng và qua được kiểm tra', () => {
    const path = newImagePath(ME, 'jpg');
    expect(path.startsWith(`${ME}/`)).toBe(true);
    expect(isOwnImagePath(ME, path)).toBe(true);
  });

  it('từ chối ảnh của người khác hoặc đường dẫn lạ', () => {
    const others = newImagePath(OTHER, 'png');
    expect(isOwnImagePath(ME, others)).toBe(false);
    expect(isOwnImagePath(ME, `${ME}/../${OTHER}/a.jpg`)).toBe(false);
    expect(isOwnImagePath(ME, `${ME}/a.jpg`)).toBe(false);
    expect(isOwnImagePath(ME, `${ME}/${OTHER}.gif`)).toBe(false);
    expect(isOwnImagePath(ME, '')).toBe(false);
  });

  it('isUuid', () => {
    expect(isUuid(ME)).toBe(true);
    expect(isUuid('1')).toBe(false);
    expect(isUuid(`${ME}' or 1=1`)).toBe(false);
  });

  it('URL công khai của ảnh', () => {
    expect(postImageUrl('https://x.supabase.co', 'abc/1.jpg')).toBe(
      'https://x.supabase.co/storage/v1/object/public/post-images/abc/1.jpg',
    );
  });
});
