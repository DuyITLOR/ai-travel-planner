import { beforeEach, describe, expect, it, vi } from 'vitest';

// Server action chạy với client Supabase giả: test không gọi mạng (quy tắc của repo).
const ME = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const OTHER = '0b7e1d2c-1111-4222-8333-944455556666';
const POST = '11111111-2222-4333-8444-555555555555';
const myImage = `${ME}/22222222-3333-4444-8555-666666666666.jpg`;

type Result = { data?: unknown; error: { code?: string; message: string } | null };

const db = {
  user: { id: ME } as { id: string } | null,
  insertResult: { error: null } as Result,
  deleteResult: { data: null, error: null } as Result,
  inserts: [] as { table: string; row: Record<string, unknown> }[],
  deletes: [] as { table: string; filters: [string, unknown][] }[],
  removed: [] as string[],
};

/** Builder giả: ghi lại filter, `await` hoặc `.maybeSingle()` trả kết quả đã đặt. */
function chain(table: string) {
  const filters: [string, unknown][] = [];
  db.deletes.push({ table, filters });
  const c = {
    eq(col: string, v: unknown) {
      filters.push([col, v]);
      return c;
    },
    select: () => c,
    maybeSingle: () => Promise.resolve(db.deleteResult),
    then: (ok: (r: Result) => unknown, fail?: (e: unknown) => unknown) =>
      Promise.resolve(db.deleteResult).then(ok, fail),
  };
  return c;
}

const fakeClient = {
  auth: { getUser: async () => ({ data: { user: db.user } }) },
  from: (table: string) => ({
    insert: (row: Record<string, unknown>) => {
      db.inserts.push({ table, row });
      return Promise.resolve(db.insertResult);
    },
    delete: () => chain(table),
  }),
  storage: {
    from: () => ({
      remove: async (paths: string[]) => {
        db.removed.push(...paths);
        return { error: null };
      },
    }),
  },
};

vi.mock('@/lib/supabase/server', () => ({ supabaseServer: async () => fakeClient }));
vi.mock('@/lib/supabase/config', () => ({ isSupabaseConfigured: true }));
const revalidatePath = vi.fn();
vi.mock('next/cache', () => ({ revalidatePath: (p: string) => revalidatePath(p) }));

const { createPost, toggleLike, addComment, deletePost } = await import('./actions');

function form(fields: Record<string, string>) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) f.set(k, v);
  return f;
}

beforeEach(() => {
  db.user = { id: ME };
  db.insertResult = { error: null };
  db.deleteResult = { data: null, error: null };
  db.inserts = [];
  db.deletes = [];
  db.removed = [];
  revalidatePath.mockClear();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('createPost', () => {
  it('chưa đăng nhập: không ghi gì', async () => {
    db.user = null;
    const r = await createPost({}, form({ body: 'xin chào' }));
    expect(r.error).toMatch(/Đăng nhập/);
    expect(db.inserts).toHaveLength(0);
  });

  it('ghi bài với tác giả lấy từ phiên, không gửi id hay created_at', async () => {
    const r = await createPost(
      {},
      form({ body: '  Đi buổi sáng  ', placeId: 'p001', imagePath: myImage }),
    );
    expect(r.ok).toBe(true);
    expect(db.inserts).toEqual([
      {
        table: 'posts',
        row: {
          author_id: ME,
          kind: 'moment',
          body: 'Đi buổi sáng',
          place_id: 'p001',
          image_path: myImage,
        },
      },
    ]);
    expect(revalidatePath).toHaveBeenCalledWith('/community');
  });

  it('từ chối ảnh nằm trong thư mục người khác', async () => {
    const r = await createPost(
      {},
      form({ body: 'x', imagePath: `${OTHER}/22222222-3333-4444-8555-666666666666.jpg` }),
    );
    expect(r.error).toMatch(/Ảnh không hợp lệ/);
    expect(db.inserts).toHaveLength(0);
    expect(db.removed).toHaveLength(0);
  });

  it('nội dung không hợp lệ: xoá ảnh đã tải lên', async () => {
    const r = await createPost({}, form({ body: '   ', imagePath: myImage }));
    expect(r.error).toBe('Viết vài chữ cho bài đăng.');
    expect(db.inserts).toHaveLength(0);
    expect(db.removed).toEqual([myImage]);
  });

  it('RLS từ chối bài quảng bá (42501): báo rõ và dọn ảnh', async () => {
    db.insertResult = { error: { code: '42501', message: 'new row violates row-level security' } };
    const r = await createPost({}, form({ body: 'giảm giá', kind: 'promo', imagePath: myImage }));
    expect(r.error).toBe('Chỉ tài khoản doanh nghiệp đã duyệt mới đăng được bài quảng bá.');
    expect(db.removed).toEqual([myImage]);
    expect(revalidatePath).not.toHaveBeenCalled();
  });

  it('lỗi khác khi ghi bài: thông báo chung', async () => {
    db.insertResult = { error: { code: '08006', message: 'connection failure' } };
    const r = await createPost({}, form({ body: 'x' }));
    expect(r.error).toBe('Không đăng được bài. Thử lại sau.');
  });
});

describe('toggleLike', () => {
  it('bấm thích hai lần (23505) không làm hỏng gì', async () => {
    db.insertResult = { error: { code: '23505', message: 'duplicate key' } };
    await expect(toggleLike(form({ postId: POST, liked: '0' }))).resolves.toBeUndefined();
    expect(db.inserts).toEqual([{ table: 'post_likes', row: { post_id: POST, user_id: ME } }]);
    expect(console.warn).not.toHaveBeenCalled();
  });

  it('bỏ thích chỉ xoá lượt thích của chính mình', async () => {
    await toggleLike(form({ postId: POST, liked: '1' }));
    expect(db.deletes).toEqual([
      {
        table: 'post_likes',
        filters: [
          ['post_id', POST],
          ['user_id', ME],
        ],
      },
    ]);
  });

  it('postId không phải uuid: không gọi database', async () => {
    await toggleLike(form({ postId: "1' or 1=1", liked: '0' }));
    expect(db.inserts).toHaveLength(0);
  });
});

describe('addComment', () => {
  it('ghi bình luận với tác giả từ phiên', async () => {
    const r = await addComment({}, form({ postId: POST, body: ' hay ' }));
    expect(r.ok).toBe(true);
    expect(db.inserts).toEqual([
      { table: 'post_comments', row: { post_id: POST, author_id: ME, body: 'hay' } },
    ]);
  });

  it('bình luận trống: báo lỗi, không ghi', async () => {
    const r = await addComment({}, form({ postId: POST, body: '  ' }));
    expect(r.error).toBe('Bình luận đang trống.');
    expect(db.inserts).toHaveLength(0);
  });
});

describe('deletePost', () => {
  it('xoá ảnh của đúng dòng vừa bị xoá', async () => {
    db.deleteResult = { data: { image_path: myImage }, error: null };
    await deletePost(form({ postId: POST }));
    expect(db.deletes[0]).toEqual({ table: 'posts', filters: [['id', POST]] });
    expect(db.removed).toEqual([myImage]);
  });

  it('không xoá được dòng nào (bài của người khác): không đụng tới ảnh', async () => {
    db.deleteResult = { data: null, error: null };
    await deletePost(form({ postId: POST }));
    expect(db.removed).toHaveLength(0);
  });
});
