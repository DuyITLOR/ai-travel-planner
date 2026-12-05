'use client';

import { useId, useState } from 'react';
import type { AnswerPair } from '@/lib/agent/answers';
import appStyles from '../../app.module.css';
import styles from './chat.module.css';

/**
 * The user's answers to the question form, shown collapsed as one line ("Đã trả lời 3 câu · …") and
 * expandable to the questions and answers in order. The api still receives the plain text of
 * contract section 4.3; this is only how the chat shows it.
 */
export function AnsweredMessage({ pairs }: { pairs: AnswerPair[] }) {
  const [open, setOpen] = useState(false);
  const listId = useId();

  return (
    <div className={styles.answered}>
      <span className={appStyles.sr}>Bạn: </span>
      <button
        type="button"
        className={styles.answeredHead}
        aria-expanded={open}
        aria-controls={listId}
        onClick={() => setOpen((o) => !o)}
      >
        <span className={styles.answeredCount}>Đã trả lời {pairs.length} câu</span>
        {!open && (
          <span className={styles.answeredPreview}>{pairs.map((p) => p.answer).join(' · ')}</span>
        )}
        <svg
          className={styles.answeredChevron}
          aria-hidden="true"
          width="16"
          height="16"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
        >
          <path d="m6 9 6 6 6-6" />
        </svg>
      </button>
      <ol id={listId} className={styles.answeredList} hidden={!open}>
        {pairs.map((p, i) => (
          <li key={`${i}-${p.question}`} className={styles.answeredItem}>
            <span className={styles.answeredQ}>{p.question}</span>
            <span className={styles.answeredA}>{p.answer}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}
