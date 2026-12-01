import { describe, expect, it } from 'vitest';
import { CommentInput, PostInput } from './posts';

describe('PostInput', () => {
  it('mặc định là khoảnh khắc, không gắn địa điểm', () => {
    expect(PostInput.parse({ body: '  Đi buổi sáng vắng, mát.  ' })).toEqual({
      body: 'Đi buổi sáng vắng, mát.',
      kind: 'moment',
      placeId: null,
    });
  });

  it('từ chối bài trống hoặc chỉ có khoảng trắng', () => {
    const r = PostInput.safeParse({ body: '   ' });
    expect(r.error?.flatten().fieldErrors.body?.[0]).toBe('Viết vài chữ cho bài đăng.');
  });

  it('từ chối bài quá 2000 ký tự', () => {
    expect(PostInput.safeParse({ body: 'a'.repeat(2001) }).success).toBe(false);
    expect(PostInput.safeParse({ body: 'a'.repeat(2000) }).success).toBe(true);
  });

  it('chỉ nhận id địa điểm dạng p001', () => {
    expect(PostInput.safeParse({ body: 'x', placeId: 'p001' }).success).toBe(true);
    expect(PostInput.safeParse({ body: 'x', placeId: "p001' or 1=1" }).success).toBe(false);
  });

  it('chỉ nhận loại moment hoặc promo', () => {
    expect(PostInput.safeParse({ body: 'x', kind: 'ad' }).success).toBe(false);
  });
});

describe('CommentInput', () => {
  const postId = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';

  it('cắt khoảng trắng, giới hạn 500 ký tự', () => {
    expect(CommentInput.parse({ postId, body: ' hay ' }).body).toBe('hay');
    expect(CommentInput.safeParse({ postId, body: 'a'.repeat(501) }).success).toBe(false);
  });

  it('từ chối postId không phải uuid', () => {
    expect(CommentInput.safeParse({ postId: '1', body: 'hay' }).success).toBe(false);
  });
});
