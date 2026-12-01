import { describe, expect, it } from 'vitest';
import { CommentInput, Feed, Post, PostInput } from './posts';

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

describe('response của api (docs/contract/posts.md)', () => {
  const author = {
    id: '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22',
    displayName: 'Linh',
    isVerifiedBusiness: false,
  };
  const post = {
    id: '11111111-2222-4333-8444-555555555555',
    kind: 'moment',
    body: 'Cà phê sáng',
    imagePath: null,
    createdAt: '2026-12-01T07:32:05.123456Z',
    author,
    place: { id: 'p001', name: 'Chợ Bến Thành' },
    likeCount: 2,
    likedByMe: true,
    comments: [
      {
        id: '22222222-3333-4444-8555-666666666666',
        postId: '11111111-2222-4333-8444-555555555555',
        body: 'Đẹp',
        createdAt: '2026-12-01T08:00:00.000000Z',
        author,
      },
    ],
  };

  it('đọc được một trang bảng tin', () => {
    expect(Feed.parse({ posts: [post], nextBefore: null }).posts[0]?.likeCount).toBe(2);
  });

  it('từ chối kind lạ và likeCount không nguyên', () => {
    expect(Post.safeParse({ ...post, kind: 'ad' }).success).toBe(false);
    expect(Post.safeParse({ ...post, likeCount: 1.5 }).success).toBe(false);
  });
});
