import type { Category } from '@/lib/places/types';
import { supabaseServer } from '@/lib/supabase/server';
import { parseCursor, topPlaceIds, type FeedFilter } from './feed';

export type FeedComment = {
  id: string;
  body: string;
  created_at: string;
  author_id: string;
  author: { display_name: string } | null;
};

export type FeedPost = {
  id: string;
  kind: 'moment' | 'promo';
  body: string;
  image_path: string | null;
  created_at: string;
  author_id: string;
  author: { display_name: string; is_verified_business: boolean } | null;
  place: { id: string; name: string } | null;
  likes: { count: number }[];
  comments: FeedComment[];
  /** Người đang xem đã like chưa (tính riêng, không nằm trong bảng). */
  likedByMe: boolean;
};

export type MyProfile = { id: string; display_name: string; is_verified_business: boolean };

export const FEED_PAGE = 20;

// Tên FK ghi rõ vì profiles nối với posts theo hai đường (tác giả, và qua post_likes).
const FEED_COLUMNS = `
  id, kind, body, image_path, created_at, author_id,
  author:profiles!posts_author_id_fkey(display_name, is_verified_business),
  place:places(id, name),
  likes:post_likes(count),
  comments:post_comments(id, body, created_at, author_id,
    author:profiles!post_comments_author_id_fkey(display_name))
`;

/** Bài mới nhất trước; `before` là created_at của bài cuối trang trước. */
export async function listFeed(
  viewerId: string | null,
  before?: string,
  filter: FeedFilter = 'all',
): Promise<{ posts: FeedPost[]; hasMore: boolean }> {
  const supabase = await supabaseServer();
  let query = supabase
    .from('posts')
    .select(FEED_COLUMNS)
    .order('created_at', { ascending: false })
    .limit(FEED_PAGE + 1);
  const cursor = parseCursor(before);
  if (cursor) query = query.lt('created_at', cursor);
  if (filter === 'photos') query = query.not('image_path', 'is', null);
  if (filter === 'promo') query = query.eq('kind', 'promo');
  if (filter === 'mine' && viewerId) query = query.eq('author_id', viewerId);

  const { data, error } = await query;
  if (error) throw new Error(`Không đọc được bảng tin: ${error.message}`);

  const rows = (data ?? []) as unknown as Omit<FeedPost, 'likedByMe'>[];
  const page = rows.slice(0, FEED_PAGE);

  let liked = new Set<string>();
  if (viewerId && page.length > 0) {
    const { data: mine, error: likeError } = await supabase
      .from('post_likes')
      .select('post_id')
      .eq('user_id', viewerId)
      .in(
        'post_id',
        page.map((p) => p.id),
      );
    if (likeError) throw new Error(`Không đọc được lượt thích: ${likeError.message}`);
    liked = new Set((mine ?? []).map((r) => r.post_id as string));
  }

  return {
    posts: page.map((p) => ({
      ...p,
      comments: [...p.comments].sort((a, b) => a.created_at.localeCompare(b.created_at)),
      likedByMe: liked.has(p.id),
    })),
    hasMore: rows.length > FEED_PAGE,
  };
}

export async function getMyProfile(userId: string): Promise<MyProfile | null> {
  const supabase = await supabaseServer();
  const { data, error } = await supabase
    .from('profiles')
    .select('id, display_name, is_verified_business')
    .eq('id', userId)
    .maybeSingle();
  if (error) throw new Error(`Không đọc được hồ sơ: ${error.message}`);
  return data as MyProfile | null;
}

/** Danh sách địa điểm cho ô "Gắn địa điểm". */
export async function placeOptions(): Promise<{ id: string; name: string; district: string }[]> {
  const supabase = await supabaseServer();
  const { data, error } = await supabase.from('places').select('id, name, district').order('name');
  if (error) throw new Error(`Không đọc được địa điểm: ${error.message}`);
  return data ?? [];
}

export type MentionedPlace = {
  id: string;
  name: string;
  category: Category;
  district: string;
  count: number;
};

/** Địa điểm được gắn nhiều nhất trong ~200 bài gần đây. */
export async function mentionedPlaces(limit = 5): Promise<MentionedPlace[]> {
  const supabase = await supabaseServer();
  const { data, error } = await supabase
    .from('posts')
    .select('place_id')
    .not('place_id', 'is', null)
    .order('created_at', { ascending: false })
    .limit(200);
  if (error) throw new Error(`Không đọc được địa điểm được nhắc: ${error.message}`);

  const top = topPlaceIds(
    (data ?? []).map((r) => r.place_id as string | null),
    limit,
  );
  if (top.length === 0) return [];

  const { data: places, error: placeError } = await supabase
    .from('places')
    .select('id, name, category, district')
    .in(
      'id',
      top.map((t) => t.id),
    );
  if (placeError) throw new Error(`Không đọc được địa điểm: ${placeError.message}`);

  const byId = new Map((places ?? []).map((p) => [p.id as string, p]));
  return top.flatMap((t) => {
    const p = byId.get(t.id);
    return p ? [{ ...(p as Omit<MentionedPlace, 'count'>), count: t.count }] : [];
  });
}
