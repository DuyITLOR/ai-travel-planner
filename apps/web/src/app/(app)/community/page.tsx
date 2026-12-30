import type { Metadata } from 'next';
import Link from 'next/link';
import { PinIcon } from '@/components/icons/PinIcon';
import { SIGN_IN_PATH } from '@/lib/auth/routes';
import { CATEGORY_LABEL } from '@/lib/places/types';
import {
  FEED_FILTERS,
  FEED_FILTER_LABEL,
  feedHref,
  parseCursor,
  parseFeedFilter,
  type FeedFilter,
} from '@/lib/posts/feed';
import { avatarUrl, postImageUrl } from '@/lib/posts/image';
import {
  getMyProfile,
  listFeed,
  mentionedPlaces,
  placeOptions,
  type FeedPost,
} from '@/lib/posts/queries';
import { initials, timeAgo } from '@/lib/posts/time';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import appStyles from '../app.module.css';
import { CategoryIcon } from '../CategoryIcon';
import { deleteComment, deletePost } from './actions';
import styles from './community.module.css';
import { Composer } from './Composer';
import { JourneyCard } from './JourneyCard';
import { CommentForm, PostActions } from './PostControls';
import { PostMedia } from './PostMedia';

export const metadata: Metadata = { title: 'AI Travel Planner' };

type SearchParams = Promise<{ before?: string; filter?: string }>;

const EMPTY_TEXT: Record<FeedFilter, string> = {
  all: 'Chưa có bài đăng nào. Hãy là người đầu tiên!',
  photos: 'Chưa có bài nào kèm ảnh.',
  promo: 'Chưa có bài quảng bá nào.',
  mine: 'Bạn chưa đăng bài nào.',
};

export default async function CommunityPage({ searchParams }: { searchParams: SearchParams }) {
  if (!isSupabaseConfigured) {
    return (
      <main className={appStyles.main}>
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  const params = await searchParams;
  const user = await currentUser();
  const filter = parseFeedFilter(params.filter, Boolean(user));
  // Cursor sai định dạng bị bỏ qua (coi như trang đầu), không làm trang lỗi.
  const before = parseCursor(params.before);
  // Bảng tin đến từ api Rust: api tắt hay lỗi thì trang vẫn hiện, kèm một dòng báo.
  const [feed, me, places, mentioned] = await Promise.all([
    orNull('feed', listFeed(before, filter)),
    user ? orNull('profile', getMyProfile()) : Promise.resolve(null),
    user ? placeOptions() : Promise.resolve([]),
    orNull('mentioned places', mentionedPlaces()),
  ]);
  const filters = FEED_FILTERS.filter((f) => f !== 'mine' || user);

  return (
    <div className={styles.page}>
      <main className={styles.layout}>
        <nav aria-label="Lọc bảng tin" className={styles.filters}>
          <h1 className={styles.title}>Cộng đồng</h1>
          {filters.map((f) => (
            <Link
              key={f}
              href={feedHref(f)}
              aria-current={f === filter ? 'page' : undefined}
              className={styles.filter}
            >
              <FilterIcon filter={f} />
              {FEED_FILTER_LABEL[f]}
            </Link>
          ))}
        </nav>

        <section aria-label="Bảng tin" className={styles.feed}>
          {user && !me ? null : me ? (
            <Composer
              places={places}
              canPromote={me.isVerifiedBusiness}
              avatar={initials(me.displayName)}
              avatarSrc={avatarUrl(SUPABASE_URL, me.avatarPath)}
              userId={me.id}
            />
          ) : (
            <p className={styles.signInLine}>
              <Link href={`${SIGN_IN_PATH}?next=/community`}>Đăng nhập</Link> để đăng khoảnh khắc,
              thích và bình luận.
            </p>
          )}

          {!feed ? (
            <p role="alert" className={styles.empty}>
              Không tải được bảng tin lúc này. Thử tải lại trang sau ít phút.
            </p>
          ) : feed.posts.length === 0 ? (
            <p className={styles.empty}>{before ? 'Không còn bài cũ hơn.' : EMPTY_TEXT[filter]}</p>
          ) : (
            feed.posts.map((p) => <Post key={p.id} post={p} viewerId={user?.id ?? null} />)
          )}

          {feed?.nextBefore && (
            <Link
              href={feedHref(filter, feed.nextBefore)}
              className={`${appStyles.ghostButton} ${styles.more}`}
            >
              Xem bài cũ hơn
            </Link>
          )}
          {before && (
            <Link href={feedHref(filter)} className={`${appStyles.ghostButton} ${styles.more}`}>
              Về bài mới nhất
            </Link>
          )}
        </section>

        <aside aria-label="Địa điểm được nhắc" className={styles.suggest}>
          <h2 className={styles.suggestTitle}>Địa điểm được nhắc</h2>
          {!mentioned || mentioned.length === 0 ? (
            <p className={styles.note}>Chưa có bài nào gắn địa điểm.</p>
          ) : (
            <ul className={styles.placeList}>
              {mentioned.map((p) => (
                <li key={p.id}>
                  <Link href={`/places/${p.id}`} className={styles.placeItem}>
                    <span className={styles.placeIcon}>
                      <CategoryIcon category={p.category} size={18} />
                    </span>
                    <span className={styles.who}>
                      <span className={styles.name}>{p.name}</span>
                      <span className={styles.note}>
                        {CATEGORY_LABEL[p.category]} · {p.district}
                      </span>
                    </span>
                    <span className={styles.note}>{p.count} bài</span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
          <Link href="/explore" className={styles.seeAll}>
            Khám phá 150 địa điểm
          </Link>
          <span className={styles.note}>Mới nhất ở trên. Bảng tin không xếp theo thuật toán.</span>
        </aside>
      </main>
    </div>
  );
}

/** Lỗi khi gọi api: ghi log và trả null để trang hiện phần còn lại. */
function AuthorAvatar({
  name,
  src,
  business,
}: {
  name: string;
  src: string | null;
  business: boolean;
}) {
  const className = `${styles.avatar} ${business ? styles.avatarBusiness : ''}`;
  // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
  if (src) return <img src={src} alt="" loading="lazy" className={className} />;
  return (
    <span aria-hidden="true" className={className}>
      {initials(name, business)}
    </span>
  );
}

async function orNull<T>(what: string, p: Promise<T>): Promise<T | null> {
  try {
    return await p;
  } catch (e) {
    console.error(`[community] loading ${what} failed:`, e);
    return null;
  }
}

const FILTER_ICON: Record<FeedFilter, string[]> = {
  all: ['M4 6h16M4 12h16M4 18h16'],
  photos: ['M4 5h16v14H4z', 'm4 15 5-5 4 4 3-3 4 4'],
  promo: ['M4 10v4h3l6 4V6L7 10z', 'M17 9a3 3 0 0 1 0 6'],
  mine: ['M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8z', 'M4 21c0-4 3.6-6.5 8-6.5s8 2.5 8 6.5'],
};

function FilterIcon({ filter }: { filter: FeedFilter }) {
  return (
    <svg
      aria-hidden="true"
      width="22"
      height="22"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {FILTER_ICON[filter].map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}

type PostProps = { post: FeedPost; viewerId: string | null };

function Post({ post, viewerId }: PostProps) {
  const name = post.author.displayName;
  const images = post.imagePaths.map((path, i) => ({
    src: postImageUrl(SUPABASE_URL, path),
    alt:
      post.imagePaths.length === 1
        ? post.place
          ? `Ảnh tại ${post.place.name}`
          : `Ảnh của ${name}`
        : `Ảnh ${i + 1}/${post.imagePaths.length} của ${name}`,
  }));

  return (
    <article className={styles.post}>
      <PostHead post={post} viewerId={viewerId} />
      {/* Nội dung ngay dưới tên, trên ảnh và hàng tim/bình luận. */}
      <PostText post={post} />
      {post.journey && <JourneyCard journey={post.journey} author={name} />}
      <PostMedia
        images={images}
        detail={
          // Cột phải của khung xem ảnh: cùng bài, cùng nút thích và bình luận như ở bảng tin.
          <div className={styles.detail}>
            <PostHead post={post} viewerId={viewerId} />
            <PostText post={post} />
            <PostDiscussion post={post} viewerId={viewerId} idPrefix="detail-comment" />
          </div>
        }
      />
      <PostDiscussion post={post} viewerId={viewerId} idPrefix="comment" />
    </article>
  );
}

function PostHead({ post, viewerId }: PostProps) {
  const name = post.author.displayName;
  const isPromo = post.kind === 'promo';
  const mine = viewerId === post.author.id;
  return (
    <header className={styles.head}>
      <AuthorAvatar
        name={name}
        src={avatarUrl(SUPABASE_URL, post.author.avatarPath)}
        business={isPromo}
      />
      <div className={styles.who}>
        <span className={styles.nameLine}>
          <span className={styles.name}>{name}</span>
          <span className={styles.dot} aria-hidden="true">
            •
          </span>
          <time dateTime={post.createdAt} className={styles.dot}>
            {timeAgo(post.createdAt)}
          </time>
        </span>
        {isPromo ? (
          <span className={styles.sponsored}>Quảng bá</span>
        ) : (
          post.place && (
            <span className={styles.sub}>
              <PinIcon size={14} className={styles.subIcon} />
              <Link
                href={`/places/${post.place.id}`}
                title={post.place.name}
                className={styles.subLink}
              >
                {post.place.name}
              </Link>
            </span>
          )
        )}
        {post.status !== 'approved' && (
          <span
            className={`${styles.reviewBadge} ${post.status === 'rejected' ? styles.reviewRejected : ''}`}
          >
            {post.status === 'pending' ? 'Chờ duyệt' : 'Bị từ chối'}
          </span>
        )}
      </div>
      {mine && (
        <form action={deletePost} className={styles.inline}>
          <input type="hidden" name="postId" value={post.id} />
          <button type="submit" className={styles.textButton} aria-label="Xoá bài đăng này">
            Xoá
          </button>
        </form>
      )}
    </header>
  );
}

function PostText({ post }: { post: FeedPost }) {
  return (
    <>
      {post.status === 'rejected' && post.reviewNote && (
        <p className={styles.reviewNote}>Lý do từ chối: {post.reviewNote}</p>
      )}
      <p className={styles.caption}>{post.body}</p>
      {post.kind === 'promo' && (
        <span className={styles.promoNote}>
          {post.place && (
            <>
              Tại <Link href={`/places/${post.place.id}`}>{post.place.name}</Link> ·{' '}
            </>
          )}
          Bài quảng bá không làm thay đổi điểm Agent đề xuất trong lịch trình.
        </span>
      )}
    </>
  );
}

/** Thích, bình luận và ô trả lời. `idPrefix` khác nhau để bảng tin và khung xem không trùng id. */
function PostDiscussion({ post, viewerId, idPrefix }: PostProps & { idPrefix: string }) {
  return (
    <>
      <div>
        <PostActions
          postId={post.id}
          liked={post.likedByMe}
          count={post.likeCount}
          signedIn={Boolean(viewerId)}
          idPrefix={idPrefix}
        />
      </div>

      {post.comments.length > 0 && (
        <ul className={styles.comments} aria-label="Bình luận">
          {post.comments.map((c) => (
            <li key={c.id} className={styles.comment}>
              <AuthorAvatar
                name={c.author.displayName}
                src={avatarUrl(SUPABASE_URL, c.author.avatarPath)}
                business={false}
              />
              {/* Tên và thời gian một dòng, nội dung dòng dưới. */}
              <div className={styles.commentMain}>
                <span className={styles.nameLine}>
                  <span className={styles.name}>{c.author.displayName}</span>
                  <span className={styles.dot} aria-hidden="true">
                    •
                  </span>
                  <time dateTime={c.createdAt} className={styles.dot}>
                    {timeAgo(c.createdAt)}
                  </time>
                </span>
                <p className={styles.commentBody}>{c.body}</p>
              </div>
              {viewerId === c.author.id && (
                <form action={deleteComment} className={styles.inline}>
                  <input type="hidden" name="commentId" value={c.id} />
                  <button
                    type="submit"
                    className={styles.textButton}
                    aria-label="Xoá bình luận của bạn"
                  >
                    Xoá
                  </button>
                </form>
              )}
            </li>
          ))}
        </ul>
      )}

      {viewerId && <CommentForm postId={post.id} idPrefix={idPrefix} />}
    </>
  );
}
