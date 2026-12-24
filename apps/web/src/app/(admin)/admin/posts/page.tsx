import { type AdminPost, POST_STATUSES, type PostStatus } from '@atp/shared';
import Link from 'next/link';
import { fetchAdminPosts } from '@/lib/admin/api';
import { ADMIN_POSTS_PATH } from '@/lib/auth/routes';
import { parseCursor } from '@/lib/posts/feed';
import { postImageUrl } from '@/lib/posts/image';
import { SUPABASE_URL } from '@/lib/supabase/config';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, isAdminCaller, load } from '../load';
import { ReadOnlyNote } from '../ReadOnlyNote';
import { ReviewForm } from '../ReviewForm';

const TAB_LABEL: Record<PostStatus, string> = {
  pending: 'Chờ duyệt',
  approved: 'Đã duyệt',
  rejected: 'Từ chối',
};

const EMPTY: Record<PostStatus, string> = {
  pending: 'Không có bài quảng bá nào đang chờ duyệt.',
  approved: 'Chưa duyệt bài quảng bá nào.',
  rejected: 'Chưa từ chối bài quảng bá nào.',
};

function parseStatus(value: unknown): PostStatus {
  return POST_STATUSES.find((s) => s === value) ?? 'pending';
}

function href(status: PostStatus, before?: string): string {
  const q = new URLSearchParams();
  if (status !== 'pending') q.set('status', status);
  if (before) q.set('before', before);
  const qs = q.toString();
  return qs ? `${ADMIN_POSTS_PATH}?${qs}` : ADMIN_POSTS_PATH;
}

type SearchParams = Promise<{ status?: string; before?: string }>;

/** Bài quảng bá theo trạng thái duyệt (docs/contract/admin.md mục 5.2, 5.3). Observer chỉ xem. */
export default async function AdminPostsPage({ searchParams }: { searchParams: SearchParams }) {
  const params = await searchParams;
  const status = parseStatus(params.status);
  const before = parseCursor(params.before);
  const [admin, page] = await Promise.all([
    isAdminCaller(),
    load('posts', fetchAdminPosts(status, before)),
  ]);

  return (
    <section aria-labelledby="admin-posts" className={styles.block}>
      <h2 id="admin-posts" className={styles.blockTitle}>
        Bài quảng bá
      </h2>
      <nav aria-label="Trạng thái bài" className={styles.tabs}>
        {POST_STATUSES.map((s) => (
          <Link
            key={s}
            href={href(s)}
            aria-current={s === status ? 'page' : undefined}
            className={styles.tab}
          >
            {TAB_LABEL[s]}
          </Link>
        ))}
      </nav>

      {!page ? (
        <p role="alert" className={styles.empty}>
          {LOAD_FAILED}
        </p>
      ) : page.posts.length === 0 ? (
        <p className={styles.empty}>{before ? 'Không còn bài cũ hơn.' : EMPTY[status]}</p>
      ) : (
        <ul className={styles.list}>
          {page.posts.map((p) => (
            <li key={p.id}>
              <PostItem post={p} canReview={admin} />
            </li>
          ))}
        </ul>
      )}

      {page?.nextBefore && (
        <Link href={href(status, page.nextBefore)} className={`${styles.button} ${styles.more}`}>
          Xem bài cũ hơn
        </Link>
      )}
      {before && (
        <Link href={href(status)} className={`${styles.button} ${styles.more}`}>
          Về bài mới nhất
        </Link>
      )}
    </section>
  );
}

function PostItem({ post, canReview }: { post: AdminPost; canReview: boolean }) {
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <span className={styles.name}>{post.author.displayName}</span>
        {!post.author.isVerifiedBusiness && (
          <span className={`${styles.badge} ${styles.badgeWarn}`}>Đã bị thu hồi doanh nghiệp</span>
        )}
        <time dateTime={post.createdAt} className={styles.meta}>
          {formatTime(post.createdAt)}
        </time>
        {post.place && (
          <Link href={`/places/${post.place.id}`} className={styles.meta}>
            {post.place.name}
          </Link>
        )}
      </header>
      <p className={styles.body}>{post.body}</p>
      {post.imagePaths.length > 0 && (
        <ul className={styles.thumbs} aria-label="Ảnh của bài">
          {post.imagePaths.map((path, i) => (
            <li key={path}>
              {/* Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>. */}
              <img
                src={postImageUrl(SUPABASE_URL, path)}
                alt={`Ảnh ${i + 1}/${post.imagePaths.length} của bài`}
                loading="lazy"
              />
            </li>
          ))}
        </ul>
      )}
      {post.status === 'pending' ? (
        canReview ? (
          <ReviewForm target="post" id={post.id} />
        ) : (
          <ReadOnlyNote />
        )
      ) : (
        <p className={styles.decision}>
          {post.status === 'approved' ? 'Đã duyệt' : 'Đã từ chối'}
          {post.reviewedAt && ` lúc ${formatTime(post.reviewedAt)}`}
          {post.reviewNote && `. Lý do: ${post.reviewNote}`}
        </p>
      )}
    </article>
  );
}
