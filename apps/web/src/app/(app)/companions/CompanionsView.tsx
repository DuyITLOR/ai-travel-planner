'use client';

import Link from 'next/link';
import {
  useActionState,
  useCallback,
  useEffect,
  useId,
  useOptimistic,
  useRef,
  useState,
} from 'react';
import { ChatIcon } from '@/components/icons/ChatIcon';
import { SparkleIcon } from '@/components/icons/SparkleIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { TRAVEL_PROFILE_PATH, messagePath } from '@/lib/auth/routes';
import { type ActionState, changeBlock, setPublic } from '@/lib/companions/actions';
import { lora } from '@/lib/fonts';
import { ReportDialog } from './ReportDialog';
import { ScanDialog, type ScanPhase } from './ScanDialog';
import { SearchForm } from './SearchForm';
import styles from './companions.module.css';
import { type CompanionsState, currentPublic, visibleState } from './visible-state';

/** Một người được gợi ý hay tìm được, đã định dạng trên server. */
export type CompanionRow = {
  userId: string;
  name: string;
  /** Chữ cái đầu của tên, hiện khi chưa có ảnh đại diện. */
  initial: string;
  bio: string | null;
  avatarSrc: string | null;
  /** `null` ở kết quả tìm: tìm kiếm không chấm điểm. */
  score: number | null;
  /** Nhãn tiếng Việt của sở thích chung. */
  interests: string[];
  pace: string | null;
  budget: string | null;
  reasons: string[];
};

/** `?q=` của trang. `active`: `rows` là kết quả tìm; `q` sai luật thì có `error` và vẫn là gợi ý. */
export type CompanionSearch = { q: string; active: boolean; error: string | null };

export type BlockedRow = { userId: string; name: string; blockedLabel: string };

/**
 * Trang /companions (docs/contract/companions.md): công tắc hồ sơ công khai ở đầu, rồi ô tìm và
 * gợi ý hay kết quả tìm (hay lời giải thích khi chưa xem được), rồi danh sách đã chặn.
 */
export function CompanionsView({
  state: pageState,
  isPublic: pagePublic,
  scoredBy,
  rows,
  search,
  hasMore,
  blocked,
}: {
  state: CompanionsState;
  isPublic: boolean;
  scoredBy: 'model' | 'rules' | null;
  rows: CompanionRow[];
  search: CompanionSearch;
  hasMore: boolean;
  blocked: BlockedRow[];
}) {
  const toggleId = useId();
  const blockedId = useId();
  const [publicState, publicAction, publicPending] = useActionState<ActionState, FormData>(
    setPublic,
    {},
  );
  const [blockState, blockAction, blockPending] = useActionState<ActionState, FormData>(
    changeBlock,
    {},
  );
  // The switch flips on click and the save runs behind it (each api call is several round trips
  // to the database). A failed save ends the transition and the switch falls back by itself.
  const [isPublic, showPublic] = useOptimistic(currentPublic(pagePublic, publicState.isPublic));
  const state = visibleState(pageState, isPublic);
  // Lifted out of the card: reporting with "Chặn luôn người này" removes the card it came from.
  const [reportNotice, setReportNotice] = useState('');
  // Turning public on reloads the suggestions, which waits for the model: show the scan dialog
  // from the submit until the action (and the revalidated page with the new rows) has finished.
  // With `?q=` the page reloads a search instead, which no model scores: no dialog.
  const [scan, setScan] = useState<ScanPhase>('closed');
  const closeScan = useCallback(() => setScan('closed'), []);
  const wasPending = useRef(false);
  useEffect(() => {
    if (wasPending.current && !publicPending) {
      setScan((s) => (s === 'scanning' ? (publicState.error ? 'closed' : 'done') : s));
    }
    wasPending.current = publicPending;
  }, [publicPending, publicState.error]);

  return (
    <>
      <section className={styles.settings} aria-labelledby={toggleId}>
        <span className={styles.settingsIcon} aria-hidden="true">
          <UsersIcon size={24} />
        </span>
        <div className={styles.settingsText}>
          <h2 id={toggleId} className={styles.settingsTitle}>
            Hồ sơ công khai
          </h2>
          <p className={styles.settingsHint}>
            {isPublic
              ? 'Người khác đang bật công khai thấy tên, giới thiệu, sở thích, nhịp đi và mức chi của bạn.'
              : 'Đang tắt: không ai thấy bạn trong gợi ý hay tìm kiếm. Bật để xem và được gợi ý.'}
          </p>
        </div>
        {state === 'needs-travel-profile' ? (
          <Link href={TRAVEL_PROFILE_PATH} className={styles.pillButton}>
            Điền hồ sơ du lịch
          </Link>
        ) : (
          <form
            action={(form) => {
              showPublic(form.get('isPublic') === '1');
              publicAction(form);
            }}
            onSubmit={() => {
              if (!isPublic && !search.active) setScan('scanning');
            }}
          >
            <input type="hidden" name="isPublic" value={isPublic ? '0' : '1'} />
            <button
              type="submit"
              className={styles.switch}
              aria-pressed={isPublic}
              disabled={publicPending}
            >
              <span className={styles.switchTrack} aria-hidden="true">
                <span className={styles.switchKnob} />
              </span>
              Công khai
            </button>
          </form>
        )}
      </section>
      <ScanDialog phase={scan} found={rows.length} scoredBy={scoredBy} onClose={closeScan} />
      {publicState.error && (
        <p role="alert" className={styles.error}>
          {publicState.error}
        </p>
      )}

      {state === 'ok' && <SearchForm q={search.q} error={search.error} />}

      {state === 'needs-travel-profile' ? (
        <div className={styles.empty}>
          <span className={styles.emptyIcon} aria-hidden="true">
            <SparkleIcon size={32} />
          </span>
          <h2 className={`${styles.emptyTitle} ${lora.className}`}>Cần hồ sơ du lịch trước</h2>
          <p className={styles.emptyText}>
            AI chấm điểm hợp nhau dựa trên sở thích, nhịp đi, mức chi và giờ rảnh trong hồ sơ du
            lịch của bạn.
          </p>
          <Link href={TRAVEL_PROFILE_PATH} className={styles.pillButton}>
            Điền hồ sơ du lịch
          </Link>
        </div>
      ) : state === 'not-public' ? (
        <div className={styles.empty}>
          <span className={styles.emptyIcon} aria-hidden="true">
            <UsersIcon size={32} />
          </span>
          <h2 className={`${styles.emptyTitle} ${lora.className}`}>Bật công khai để xem gợi ý</h2>
          <p className={styles.emptyText}>
            Chỉ người cũng bật công khai mới thấy nhau. Bạn tắt lúc nào cũng được, và tắt là biến
            mất khỏi gợi ý và tìm kiếm ngay.
          </p>
        </div>
      ) : rows.length === 0 && search.active ? (
        <div className={styles.empty}>
          <span className={styles.emptyIcon} aria-hidden="true">
            <UsersIcon size={32} />
          </span>
          <h2 className={`${styles.emptyTitle} ${lora.className}`}>Không tìm thấy ai</h2>
          <p className={styles.emptyText}>
            Không có người nào đang công khai có tên khớp “{search.q}”. Thử gõ ít chữ hơn.
          </p>
        </div>
      ) : rows.length === 0 ? (
        <div className={styles.empty}>
          <span className={styles.emptyIcon} aria-hidden="true">
            <UsersIcon size={32} />
          </span>
          <h2 className={`${styles.emptyTitle} ${lora.className}`}>Chưa có ai để gợi ý</h2>
          <p className={styles.emptyText}>
            Chưa có người nào khác bật công khai. Quay lại sau nhé.
          </p>
        </div>
      ) : (
        <section
          aria-label={search.active ? 'Kết quả tìm' : 'Gợi ý bạn đồng hành'}
          className={styles.results}
        >
          {search.active ? (
            <p className={styles.found}>
              {hasMore
                ? `Hơn ${rows.length} người khớp “${search.q}”, đây là ${rows.length} người đầu. Gõ rõ hơn để thu hẹp.`
                : `Tìm thấy ${rows.length} người khớp “${search.q}”.`}
            </p>
          ) : (
            <p className={styles.scoredBy}>
              <SparkleIcon size={18} />
              {scoredBy === 'model'
                ? 'AI chấm điểm hợp nhau từ hồ sơ du lịch của hai người.'
                : 'Điểm tính theo hồ sơ du lịch của hai người (AI tạm thời không chấm được).'}
            </p>
          )}
          <ol className={styles.list}>
            {rows.map((r) => (
              <li key={r.userId} className={styles.card}>
                <div className={styles.cardTop}>
                  <span className={styles.avatar} aria-hidden="true">
                    {r.avatarSrc ? (
                      // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
                      <img src={r.avatarSrc} alt="" loading="lazy" decoding="async" />
                    ) : (
                      r.initial
                    )}
                  </span>
                  <div className={styles.cardHead}>
                    <h3 className={styles.cardName}>{r.name}</h3>
                    {r.bio && <p className={styles.bio}>{r.bio}</p>}
                  </div>
                  {r.score !== null && (
                    <span className={styles.score} aria-label={`Điểm hợp ${r.score} trên 100`}>
                      <strong aria-hidden="true">{r.score}</strong>
                      <span aria-hidden="true">điểm hợp</span>
                    </span>
                  )}
                </div>

                {r.interests.length > 0 && (
                  <ul className={styles.chips} aria-label="Sở thích chung">
                    {r.interests.map((i) => (
                      <li key={i} className={styles.chip}>
                        {i}
                      </li>
                    ))}
                  </ul>
                )}
                {(r.pace || r.budget) && (
                  <p className={styles.meta}>
                    {r.pace && <span>Nhịp đi: {r.pace}</span>}
                    {r.budget && <span>Mức chi: {r.budget}/ngày</span>}
                  </p>
                )}
                {r.reasons.length > 0 && (
                  <p className={styles.reasons}>Hợp vì: {r.reasons.join(' · ')}</p>
                )}

                <div className={styles.cardFoot}>
                  <Link
                    href={messagePath(r.userId)}
                    className={`${styles.pillButton} ${styles.messageButton}`}
                    aria-label={`Nhắn tin cho ${r.name}`}
                  >
                    <ChatIcon size={20} />
                    Nhắn tin
                  </Link>
                  <ReportDialog userId={r.userId} name={r.name} onReported={setReportNotice} />
                  <form action={blockAction}>
                    <input type="hidden" name="userId" value={r.userId} />
                    <input type="hidden" name="name" value={r.name} />
                    <input type="hidden" name="intent" value="block" />
                    <button
                      type="submit"
                      className={styles.outlineButton}
                      disabled={blockPending}
                      aria-label={`Chặn ${r.name}`}
                    >
                      Chặn
                    </button>
                  </form>
                </div>
              </li>
            ))}
          </ol>
        </section>
      )}

      <p role="status" className={styles.notice}>
        {reportNotice}
      </p>

      {blockState.error ? (
        <p role="alert" className={styles.error}>
          {blockState.error}
        </p>
      ) : (
        <p role="status" className={styles.notice}>
          {blockState.notice}
        </p>
      )}

      <section className={styles.blocked} aria-labelledby={blockedId}>
        <h2 id={blockedId} className={`${styles.blockedTitle} ${lora.className}`}>
          Đã chặn
        </h2>
        <p className={styles.blockedHint}>
          Người bị chặn và bạn không thấy nhau trong gợi ý và tìm kiếm, và không nhắn tin được cho
          nhau. Tên và bài đăng cộng đồng vẫn hiện như bình thường.
        </p>
        {blocked.length === 0 ? (
          <p className={styles.blockedEmpty}>Bạn chưa chặn ai.</p>
        ) : (
          <ul className={styles.blockedList}>
            {blocked.map((b) => (
              <li key={b.userId} className={styles.blockedItem}>
                <span className={styles.blockedName}>
                  {b.name}
                  <span className={styles.blockedDate}>Chặn ngày {b.blockedLabel}</span>
                </span>
                <form action={blockAction}>
                  <input type="hidden" name="userId" value={b.userId} />
                  <input type="hidden" name="name" value={b.name} />
                  <input type="hidden" name="intent" value="unblock" />
                  <button
                    type="submit"
                    className={styles.outlineButton}
                    disabled={blockPending}
                    aria-label={`Bỏ chặn ${b.name}`}
                  >
                    Bỏ chặn
                  </button>
                </form>
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
