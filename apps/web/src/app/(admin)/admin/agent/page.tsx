import { AGENT_CONVERSATIONS_LIMIT_DEFAULT, type AdminAgentConversation } from '@atp/shared';
import Link from 'next/link';
import { fetchAgentConversations } from '@/lib/admin/api';
import { ADMIN_AGENT_PATH, adminAgentConversationPath } from '@/lib/auth/routes';
import styles from '../admin.module.css';
import { LOAD_FAILED, formatTime, load } from '../load';
import { outcomeIsGood, outcomeLabel } from './TraceTimeline';

/** Mục 1 của admin.md: id là UUID dạng 36 ký tự có gạch nối. */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type SearchParams = Promise<{ id?: string | string[] }>;

/** Nhật ký Agent: cuộc chat Agent của mọi người, tra theo id cuộc hoặc runId (admin.md 5.11). */
export default async function AdminAgentPage({ searchParams }: { searchParams: SearchParams }) {
  const raw = (await searchParams).id;
  const query = (typeof raw === 'string' ? raw : '').trim();
  const invalid = query !== '' && !UUID.test(query);

  return (
    <section aria-labelledby="admin-agent" className={styles.block}>
      <h2 id="admin-agent" className={styles.blockTitle}>
        Nhật ký Agent
      </h2>
      <p className={styles.meta}>
        Mỗi lượt Agent có một mã lượt chạy (runId); mọi dòng log của lượt đó trên server mang cùng
        mã (<code className={styles.code}>run_id</code>). Admin đọc được chữ người dùng gõ cho
        Agent: chỉ mở khi cần tra một lượt.
      </p>
      <form method="get" action={ADMIN_AGENT_PATH} role="search" className={styles.search}>
        <label className={styles.field}>
          Mã cuộc chat hoặc mã lượt chạy
          <input
            name="id"
            defaultValue={query}
            className={styles.input}
            placeholder="vd. 0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650"
            autoComplete="off"
            spellCheck={false}
            aria-invalid={invalid || undefined}
            aria-describedby={invalid ? 'agent-id-error' : undefined}
          />
        </label>
        <div className={styles.actions}>
          <button type="submit" className={`${styles.button} ${styles.primary}`}>
            Tìm
          </button>
          {query !== '' && (
            <Link href={ADMIN_AGENT_PATH} className={styles.button}>
              Xem tất cả
            </Link>
          )}
        </div>
        {invalid && (
          <p id="agent-id-error" role="alert" className={styles.error}>
            Mã phải là UUID 36 ký tự có gạch nối.
          </p>
        )}
      </form>
      {!invalid && <ConversationList query={query} />}
    </section>
  );
}

async function ConversationList({ query }: { query: string }) {
  const data = await load(
    'agent conversations',
    fetchAgentConversations(AGENT_CONVERSATIONS_LIMIT_DEFAULT, query || undefined),
  );
  if (!data) {
    return (
      <p role="alert" className={styles.empty}>
        {LOAD_FAILED}
      </p>
    );
  }
  if (data.conversations.length === 0) {
    return (
      <p className={styles.empty}>
        {query
          ? 'Không có cuộc chat hay lượt chạy nào với mã này.'
          : 'Chưa có cuộc chat Agent nào.'}
      </p>
    );
  }
  return (
    <ul className={styles.list}>
      {data.conversations.map((c) => (
        <li key={c.id}>
          <ConversationItem conversation={c} query={query} />
        </li>
      ))}
    </ul>
  );
}

function ConversationItem({
  conversation: c,
  query,
}: {
  conversation: AdminAgentConversation;
  query: string;
}) {
  // Tìm bằng runId thì mở thẳng tới lượt đó trong trang chi tiết.
  const byRun = query !== '' && query.toLowerCase() !== c.id.toLowerCase();
  const href = `${adminAgentConversationPath(c.id)}${byRun ? `#run-${query.toLowerCase()}` : ''}`;
  return (
    <article className={styles.item}>
      <header className={styles.itemHead}>
        <Link href={href} className={styles.name}>
          {c.title}
        </Link>
        {c.lastOutcome && (
          <span
            className={`${styles.badge} ${outcomeIsGood(c.lastOutcome) ? '' : styles.badgeWarn}`}
          >
            {outcomeLabel(c.lastOutcome)}
          </span>
        )}
      </header>
      <dl className={styles.facts}>
        <dt>Người dùng</dt>
        <dd>
          {c.ownerName ?? 'Chưa có tên'} <code className={styles.code}>{c.userId}</code>
        </dd>
        <dt>Cập nhật</dt>
        <dd>
          <time dateTime={c.updatedAt}>{formatTime(c.updatedAt)}</time>
          {` (tạo ${formatTime(c.createdAt)})`}
        </dd>
        <dt>Tin, lượt</dt>
        <dd>
          {c.messageCount} tin, {c.runCount} lượt có trace
        </dd>
        <dt>Mã cuộc</dt>
        <dd>
          <code className={styles.code}>{c.id}</code>
        </dd>
      </dl>
    </article>
  );
}
