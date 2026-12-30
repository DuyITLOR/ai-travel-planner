import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với api client và Supabase giả: test không gọi mạng (quy tắc của repo).
const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const OTHER = '0b7e1d2c-1111-4222-8333-944455556666';
const POST = '11111111-2222-4333-8444-555555555555';
const COMMENT = '33333333-2222-4333-8444-555555555555';
const myImage = `${ME}/22222222-3333-4444-8555-666666666666.jpg`;
const myImage2 = `${ME}/44444444-3333-4444-8555-666666666666.png`;

const state = {
  user: { id: ME } as { id: string } | null,
  removed: [] as string[],
};

const fakeSupabase = {
  auth: { getUser: async () => ({ data: { user: state.user } }) },
  storage: {
    from: () => ({
      remove: async (paths: string[]) => {
        state.removed.push(...paths);
        return { error: null };
      },
    }),
  },
};

vi.mock('@/lib/supabase/server', () => ({ supabaseServer: async () => fakeSupabase }));
vi.mock('@/lib/supabase/config', () => ({ isSupabaseConfigured: true }));
const revalidatePath = vi.fn();
vi.mock('next/cache', () => ({ revalidatePath: (p: string) => revalidatePath(p) }));

class ApiProblem extends Error {
  constructor(
    readonly status: number,
    readonly slug: string,
    readonly pointers: string[] = [],
  ) {
    super(`api ${status} ${slug}`);
  }
}
const api = {
  createPostApi: vi.fn(),
  deletePostApi: vi.fn(),
  setLikeApi: vi.fn(),
  addCommentApi: vi.fn(),
  deleteCommentApi: vi.fn(),
};
vi.mock('@/lib/posts/api', () => ({ ApiProblem, ...api }));

const { createPost, shareJourney, toggleLike, addComment, deletePost, deleteComment } =
  await import('./actions');

function form(fields: Record<string, string | string[]>) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) {
    for (const one of Array.isArray(v) ? v : [v]) f.append(k, one);
  }
  return f;
}

beforeEach(() => {
  state.user = { id: ME };
  state.removed = [];
  for (const fn of Object.values(api)) fn.mockReset();
  revalidatePath.mockClear();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('createPost', () => {
  it('chưa đăng nhập: không gọi api', async () => {
    state.user = null;
    const r = await createPost({}, form({ body: 'xin chào' }));
    expect(r.error).toMatch(/Đăng nhập/);
    expect(api.createPostApi).not.toHaveBeenCalled();
  });

  it('gửi bài đã chuẩn hoá cho api, không kèm tác giả, id hay created_at', async () => {
    const r = await createPost(
      {},
      form({ body: '  Đi buổi sáng  ', placeId: 'p001', imagePaths: [myImage, myImage2] }),
    );
    expect(r.ok).toBe(true);
    expect(api.createPostApi).toHaveBeenCalledWith({
      body: 'Đi buổi sáng',
      kind: 'moment',
      placeId: 'p001',
      imagePaths: [myImage, myImage2],
    });
    expect(revalidatePath).toHaveBeenCalledWith('/community');
  });

  it('bài quảng bá báo đang chờ admin duyệt; khoảnh khắc không có thông báo', async () => {
    const promo = await createPost({}, form({ body: 'Giảm 20%', kind: 'promo' }));
    expect(promo).toMatchObject({ ok: true, notice: 'Bài quảng bá đang chờ admin duyệt.' });
    expect(api.createPostApi).toHaveBeenCalledWith(expect.objectContaining({ kind: 'promo' }));
    const moment = await createPost({}, form({ body: 'Cà phê sáng', kind: 'moment' }));
    expect(moment.ok).toBe(true);
    expect(moment.notice).toBeUndefined();
  });

  it('từ chối ảnh nằm trong thư mục người khác', async () => {
    const r = await createPost(
      {},
      form({
        body: 'x',
        imagePaths: [myImage, `${OTHER}/22222222-3333-4444-8555-666666666666.jpg`],
      }),
    );
    expect(r.error).toMatch(/Ảnh không hợp lệ/);
    expect(api.createPostApi).not.toHaveBeenCalled();
    expect(state.removed).toHaveLength(0);
  });

  it('từ chối hơn 4 ảnh hoặc ảnh trùng', async () => {
    const five = [1, 2, 3, 4, 5].map((i) => `${ME}/2222222${i}-3333-4444-8555-666666666666.jpg`);
    expect((await createPost({}, form({ body: 'x', imagePaths: five }))).error).toMatch(
      /Ảnh không hợp lệ/,
    );
    expect(
      (await createPost({}, form({ body: 'x', imagePaths: [myImage, myImage] }))).error,
    ).toMatch(/Ảnh không hợp lệ/);
    expect(api.createPostApi).not.toHaveBeenCalled();
  });

  it('nội dung không hợp lệ: xoá ảnh đã tải lên, không gọi api', async () => {
    const r = await createPost({}, form({ body: '   ', imagePaths: [myImage, myImage2] }));
    expect(r.error).toBe('Viết vài chữ cho bài đăng.');
    expect(api.createPostApi).not.toHaveBeenCalled();
    expect(state.removed).toEqual([myImage, myImage2]);
  });

  it('api từ chối bài quảng bá: báo rõ và dọn ảnh', async () => {
    api.createPostApi.mockRejectedValue(new ApiProblem(403, 'not-verified-business'));
    const r = await createPost({}, form({ body: 'giảm giá', kind: 'promo', imagePaths: myImage }));
    expect(r.error).toBe('Chỉ tài khoản doanh nghiệp đã duyệt mới đăng được bài quảng bá.');
    expect(state.removed).toEqual([myImage]);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('api báo địa điểm không có: câu tiếng Việt cho đúng trường', async () => {
    api.createPostApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/placeId']));
    const r = await createPost({}, form({ body: 'x', placeId: 'p999' }));
    expect(r.error).toBe('Địa điểm không hợp lệ.');
  });

  it('api báo ảnh sai ở một vị trí: câu tiếng Việt về ảnh', async () => {
    api.createPostApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/imagePaths/1']));
    const r = await createPost({}, form({ body: 'x', imagePaths: [myImage, myImage2] }));
    expect(r.error).toMatch(/Ảnh không hợp lệ/);
    expect(state.removed).toEqual([myImage, myImage2]);
  });

  it('api không trả lời được: thông báo chung', async () => {
    api.createPostApi.mockRejectedValue(new TypeError('fetch failed'));
    const r = await createPost({}, form({ body: 'x' }));
    expect(r.error).toBe('Không đăng được bài. Thử lại sau.');
  });
});

describe('shareJourney', () => {
  it('chưa đăng nhập: không gọi api', async () => {
    state.user = null;
    const r = await shareJourney({}, form({ body: 'x', journeyPlaceIds: ['p001', 'p002'] }));
    expect(r.error).toMatch(/Đăng nhập/);
    expect(api.createPostApi).not.toHaveBeenCalled();
  });

  it('đăng bài khoảnh khắc với các nơi theo đúng thứ tự', async () => {
    const r = await shareJourney(
      {},
      form({ body: ' Đi chơi ', journeyPlaceIds: ['p003', 'p001'] }),
    );
    expect(r.ok).toBe(true);
    expect(api.createPostApi).toHaveBeenCalledWith({
      body: 'Đi chơi',
      kind: 'moment',
      placeId: null,
      imagePaths: [],
      journeyPlaceIds: ['p003', 'p001'],
    });
    expect(revalidatePath).toHaveBeenCalledWith('/community');
  });

  it('dưới 2 nơi: báo lỗi, không gọi api', async () => {
    const r = await shareJourney({}, form({ body: 'x', journeyPlaceIds: 'p001' }));
    expect(r.error).toBe('Chọn ít nhất 2 nơi để chia sẻ.');
    expect(api.createPostApi).not.toHaveBeenCalled();
  });

  it('api báo có nơi chưa check-in: câu tiếng Việt cho đúng trường', async () => {
    api.createPostApi.mockRejectedValue(new ApiProblem(400, 'validation', ['/journeyPlaceIds']));
    const r = await shareJourney({}, form({ body: 'x', journeyPlaceIds: ['p001', 'p002'] }));
    expect(r.error).toMatch(/không còn trong mục Đã đi/);
  });
});

describe('toggleLike', () => {
  it('chưa thích thì thích, đã thích thì bỏ thích', async () => {
    await toggleLike(form({ postId: POST, liked: '0' }));
    await toggleLike(form({ postId: POST, liked: '1' }));
    expect(api.setLikeApi.mock.calls).toEqual([
      [POST, true],
      [POST, false],
    ]);
  });

  it('postId không phải uuid: không gọi api', async () => {
    await toggleLike(form({ postId: "1' or 1=1", liked: '0' }));
    expect(api.setLikeApi).not.toHaveBeenCalled();
  });

  it('api lỗi: không ném ra ngoài, chỉ ghi log', async () => {
    api.setLikeApi.mockRejectedValue(new ApiProblem(404, 'post-not-found'));
    await expect(toggleLike(form({ postId: POST, liked: '0' }))).resolves.toBeUndefined();
    expect(console.warn).toHaveBeenCalled();
  });
});

describe('addComment', () => {
  it('gửi bình luận đã bỏ khoảng trắng', async () => {
    const r = await addComment({}, form({ postId: POST, body: ' hay ' }));
    expect(r.ok).toBe(true);
    expect(api.addCommentApi).toHaveBeenCalledWith(POST, 'hay');
  });

  it('bình luận trống: báo lỗi, không gọi api', async () => {
    const r = await addComment({}, form({ postId: POST, body: '  ' }));
    expect(r.error).toBe('Bình luận đang trống.');
    expect(api.addCommentApi).not.toHaveBeenCalled();
  });

  it('bài đã bị xoá: báo rõ', async () => {
    api.addCommentApi.mockRejectedValue(new ApiProblem(404, 'post-not-found'));
    const r = await addComment({}, form({ postId: POST, body: 'hay' }));
    expect(r.error).toBe('Bài đăng này không còn nữa.');
  });
});

describe('deletePost', () => {
  it('xoá mọi ảnh mà api trả về cho đúng bài vừa xoá', async () => {
    api.deletePostApi.mockResolvedValue([myImage, myImage2]);
    await deletePost(form({ postId: POST }));
    expect(api.deletePostApi).toHaveBeenCalledWith(POST);
    expect(state.removed).toEqual([myImage, myImage2]);
  });

  it('bài của người khác (403): không đụng tới ảnh', async () => {
    api.deletePostApi.mockRejectedValue(new ApiProblem(403, 'not-post-author'));
    await deletePost(form({ postId: POST }));
    expect(state.removed).toHaveLength(0);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('bài không có ảnh: không gọi Storage', async () => {
    api.deletePostApi.mockResolvedValue([]);
    await deletePost(form({ postId: POST }));
    expect(state.removed).toHaveLength(0);
  });
});

describe('deleteComment', () => {
  it('gọi api với id bình luận', async () => {
    await deleteComment(form({ commentId: COMMENT }));
    expect(api.deleteCommentApi).toHaveBeenCalledWith(COMMENT);
  });
});
