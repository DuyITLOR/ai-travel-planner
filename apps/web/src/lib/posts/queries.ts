import type { Post, Profile } from '@atp/shared';
import { CATEGORY_LABEL, type Category } from '@/lib/places/types';
import { supabaseServer } from '@/lib/supabase/server';
import { fetchFeed, fetchMe, fetchMentionedPlaces } from './api';
import type { FeedFilter } from './feed';

export type FeedPost = Post;
export type MyProfile = Profile;

/** Bài mới nhất trước; `before` là createdAt của bài cuối trang trước (đã qua parseCursor). */
export async function listFeed(
  before: string | undefined,
  filter: FeedFilter,
): Promise<{ posts: FeedPost[]; nextBefore: string | null }> {
  return fetchFeed(filter, before);
}

export async function getMyProfile(): Promise<MyProfile> {
  return fetchMe();
}

/** Danh sách địa điểm cho ô "Gắn địa điểm": dữ liệu địa điểm công khai, đọc thẳng bảng places. */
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

/** Địa điểm được gắn nhiều nhất trong 200 bài gần đây. */
export async function mentionedPlaces(limit = 5): Promise<MentionedPlace[]> {
  const places = await fetchMentionedPlaces(limit);
  // api trả chuỗi; chỉ giữ loại mà web biết vẽ icon.
  return places.flatMap((p) =>
    p.category in CATEGORY_LABEL ? [{ ...p, category: p.category as Category }] : [],
  );
}
