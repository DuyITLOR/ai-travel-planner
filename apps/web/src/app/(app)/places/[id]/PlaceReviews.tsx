import { fetchPlaceReviews } from '@/lib/notebook/api';
import { averageLabel, dateLabel, starText } from '@/lib/notebook/view';
import { avatarUrl } from '@/lib/posts/image';
import { initials } from '@/lib/posts/time';
import { SUPABASE_URL } from '@/lib/supabase/config';
import appStyles from '../../app.module.css';
import styles from '../../notebook/notebook.module.css';

/**
 * "Review từ người đã đến" (artboard so-dia-diem-3): sao trung bình, số review và các review mới
 * nhất. Khách cũng xem được. api lỗi thì báo một dòng, phần còn lại của trang vẫn hiện.
 */
export async function PlaceReviews({ placeId }: { placeId: string }) {
  const data = await fetchPlaceReviews(placeId).catch(() => null);

  return (
    <section className={appStyles.section} aria-labelledby="place-reviews">
      <h2 id="place-reviews" className={appStyles.h2}>
        Review từ người đã đến
      </h2>
      {data === null ? (
        <p className={appStyles.small}>Chưa tải được review. Thử tải lại trang.</p>
      ) : data.average === null ? (
        <p className={appStyles.small}>
          Chưa có review nào. Check-in tại đây rồi viết review đầu tiên.
        </p>
      ) : (
        <div className={styles.reviews}>
          <div className={styles.summary}>
            <span className={styles.average}>{averageLabel(data.average)}</span>
            <span
              role="img"
              className={styles.stars}
              aria-label={`${averageLabel(data.average)} trên 5 sao`}
            >
              {starText(data.average)}
            </span>
            <span className={appStyles.small}>({data.count} review)</span>
          </div>
          <ul className={styles.reviewList}>
            {data.reviews.map((r) => {
              const src = avatarUrl(SUPABASE_URL, r.author.avatarPath);
              return (
                <li key={r.author.id} className={styles.reviewItem}>
                  <span className={styles.avatar} aria-hidden="true">
                    {/* Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>. */}
                    {src ? <img src={src} alt="" loading="lazy" /> : initials(r.author.displayName)}
                  </span>
                  <div className={styles.reviewBody}>
                    <span className={styles.reviewAuthor}>{r.author.displayName}</span>
                    <span className={styles.reviewMeta}>
                      <span
                        role="img"
                        className={styles.stars}
                        aria-label={`${r.rating} trên 5 sao`}
                      >
                        {starText(r.rating)}
                      </span>
                      · {dateLabel(r.updatedAt)}
                    </span>
                    {r.body && <p className={styles.quote}>{r.body}</p>}
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </section>
  );
}
