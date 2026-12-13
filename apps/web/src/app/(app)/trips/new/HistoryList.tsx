'use client';

import type { ConversationSummary } from '@atp/shared';
import { conversationHref, formatUpdatedAt, groupByDay, historyLabel } from '@/lib/agent/history';
import { BackToForm } from './BackToForm';
import styles from './chat.module.css';

export type HistoryState =
  { status: 'loading' } | { status: 'error' } | { status: 'ready'; items: ConversationSummary[] };

type Props = {
  state: HistoryState;
  activeId: string | null;
  onOpen: (id: string) => void;
  onRetry: () => void;
  /** Chỉ cột trái có nút này; trên điện thoại "Cuộc mới" nằm trong khung chat. */
  onNewChat?: () => void;
  /** `sidebar`: cột trái trên máy tính; `inline`: trên điện thoại, phía trên màn hình trống. */
  variant: 'sidebar' | 'inline';
};

function PenIcon() {
  return (
    <svg
      aria-hidden="true"
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" />
    </svg>
  );
}

/**
 * Các cuộc trò chuyện của tài khoản (docs/contract/agent.md mục 4.6), như cột trái của ChatGPT:
 * nút cuộc mới ở trên, rồi các nhóm theo ngày, mỗi cuộc một dòng. Mỗi cuộc là một liên kết thật tới
 * `?c=<id>` (mở được ở tab mới); bấm thường thì chat mở cuộc tại chỗ, không tải lại trang.
 */
export function HistoryList({ state, activeId, onOpen, onRetry, onNewChat, variant }: Props) {
  // Trên điện thoại danh sách nằm trong màn hình trống: chưa có cuộc nào thì không chiếm chỗ.
  if (variant === 'inline' && state.status === 'ready' && state.items.length === 0) return null;

  return (
    <nav
      className={variant === 'sidebar' ? styles.history : styles.historyInline}
      aria-label="Lịch sử trò chuyện"
    >
      {variant === 'sidebar' && <BackToForm />}
      {onNewChat && (
        <button type="button" className={styles.historyNew} onClick={onNewChat}>
          <PenIcon />
          Cuộc trò chuyện mới
        </button>
      )}
      {state.status === 'loading' && <p className={styles.historyNote}>Đang tải lịch sử…</p>}
      {state.status === 'error' && (
        <div className={styles.historyNote}>
          <p className={styles.historyNoteText}>Không tải được lịch sử.</p>
          <button type="button" className={styles.historyRetry} onClick={onRetry}>
            Thử lại
          </button>
        </div>
      )}
      {state.status === 'ready' && state.items.length === 0 && (
        <p className={styles.historyNote}>Các cuộc trò chuyện của bạn sẽ hiện ở đây.</p>
      )}
      {state.status === 'ready' &&
        groupByDay(state.items).map((group) => (
          <section key={group.label} className={styles.historyGroup}>
            <h2 className={styles.historyTitle}>{group.label}</h2>
            <ul className={styles.historyList}>
              {group.items.map((c) => (
                <li key={c.id}>
                  <a
                    href={conversationHref(c.id)}
                    className={styles.historyItem}
                    title={`${c.title} · ${formatUpdatedAt(c.updatedAt)}`}
                    aria-current={c.id === activeId ? 'page' : undefined}
                    onClick={(e) => {
                      // Ctrl/Cmd/Shift/nút giữa: để trình duyệt mở tab hay cửa sổ mới như mọi liên kết.
                      if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey)
                        return;
                      e.preventDefault();
                      onOpen(c.id);
                    }}
                  >
                    {historyLabel(c.title)}
                  </a>
                </li>
              ))}
            </ul>
          </section>
        ))}
    </nav>
  );
}
