import { describe, expect, it } from 'vitest';
import {
  CommentInput,
  DeletedPost,
  JourneyShareInput,
  Feed,
  Post,
  PostInput,
  Profile,
  ProfileUpdateInput,
} from './posts';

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

describe('JourneyShareInput', () => {
  it('giữ thứ tự; cần 2–200 nơi khác nhau, đúng dạng id', () => {
    const ok = JourneyShareInput.parse({ body: ' x ', journeyPlaceIds: ['p003', 'p001'] });
    expect(ok).toEqual({ body: 'x', journeyPlaceIds: ['p003', 'p001'] });
    const many = Array.from({ length: 201 }, (_, i) => `p${String(i).padStart(3, '0')}`);
    for (const journeyPlaceIds of [[], ['p001'], ['p001', 'p001'], ['p001', 'x'], many]) {
      expect(JourneyShareInput.safeParse({ body: 'x', journeyPlaceIds }).success).toBe(false);
    }
  });
});

describe('response của api (docs/contract/posts.md)', () => {
  const author = {
    id: '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22',
    displayName: 'Linh',
    avatarPath: null,
    isVerifiedBusiness: false,
  };
  const post = {
    id: '11111111-2222-4333-8444-555555555555',
    kind: 'moment',
    body: 'Cà phê sáng',
    imagePaths: [] as string[],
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

  it('đọc nhiều ảnh và ảnh đại diện; hơn 4 ảnh là sai', () => {
    const paths = ['a/1.jpg', 'a/2.jpg', 'a/3.png'];
    const parsed = Post.parse({
      ...post,
      imagePaths: paths,
      imagePath: paths[0],
      author: { ...author, avatarPath: 'a/me.jpg' },
    });
    expect(parsed.imagePaths).toEqual(paths);
    expect(parsed.author.avatarPath).toBe('a/me.jpg');
    expect(Post.safeParse({ ...post, imagePaths: [...paths, 'x', 'y'] }).success).toBe(false);
  });

  it('api bản trước (chỉ có imagePath, chưa có avatarPath) vẫn đọc được', () => {
    const oldAuthor: Partial<typeof author> = { ...author };
    delete oldAuthor.avatarPath;
    const oldPost: Partial<typeof post> = { ...post };
    delete oldPost.imagePaths;
    const parsed = Post.parse({ ...oldPost, imagePath: 'a/1.jpg', author: oldAuthor });
    expect(parsed.imagePaths).toEqual(['a/1.jpg']);
    expect(parsed.author.avatarPath).toBeNull();
    expect(DeletedPost.parse({ imagePath: null }).imagePaths).toEqual([]);
    expect(DeletedPost.parse({ imagePaths: ['a/1.jpg', 'a/2.jpg'], imagePath: 'a/1.jpg' })).toEqual(
      {
        imagePaths: ['a/1.jpg', 'a/2.jpg'],
      },
    );
  });

  it('hồ sơ có bio; bio rỗng khi sửa thành null', () => {
    expect(Profile.parse({ ...author, bio: 'Mê cà phê' }).bio).toBe('Mê cà phê');
    expect(Profile.parse(author).bio).toBeNull();
    expect(ProfileUpdateInput.parse({ displayName: '  Dâng ', bio: '   ' })).toEqual({
      displayName: 'Dâng',
      bio: null,
    });
    expect(ProfileUpdateInput.safeParse({ displayName: ' ', bio: null }).success).toBe(false);
  });

  it('journey: đọc các nơi; api bản trước không gửi thì là null; dưới 2 nơi là sai hợp đồng', () => {
    const stop = { id: 'p001', name: 'Chợ Bến Thành', district: 'Quận 1', lat: 10.77, lon: 106.7 };
    const journey = { stops: [stop, { ...stop, id: 'p002' }] };
    expect(Post.parse({ ...post, journey }).journey).toEqual(journey);
    expect(Post.parse(post).journey).toBeNull();
    expect(Post.safeParse({ ...post, journey: { stops: [stop] } }).success).toBe(false);
  });
});
