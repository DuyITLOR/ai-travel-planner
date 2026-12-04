'use client';

import type { AgentQuestion } from '@atp/shared';
import { useEffect, useId, useRef, useState } from 'react';
import {
  type Answer,
  type AnswerPair,
  OTHER_MAX,
  answerPairs,
  answerText,
  emptyAnswer,
  isAnswered,
} from '@/lib/agent/answers';
import appStyles from '../../app.module.css';
import styles from './chat.module.css';

/** Pause after a single choice before the next question shows, so the pick is seen first. */
const ADVANCE_MS = 250;
/** Number keys pick options 1–9; more than 9 options keep the mouse and Tab. */
const KEY_OPTIONS = 9;

function Icon({ d, size = 16 }: { d: string; size?: number }) {
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.25"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={d} />
    </svg>
  );
}

const CHECK = 'M20 6 9 17l-5-5';
const PREV = 'm15 18-6-6 6-6';
const NEXT = 'm9 18 6-6-6-6';
const PEN = 'M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z';

/**
 * Câu hỏi lại của Agent (docs/contract/agent.md mục 3 Question, 4.3), hiện từng câu một như thẻ lựa
 * chọn: các lựa chọn là từng hàng có số (bấm hoặc gõ phím số), hàng cuối là "Khác" để tự nhập; chọn
 * một đáp án thì qua câu kế, "‹ n/N ›" để đi lại. Câu trả lời gửi một lần thành một tin của người
 * dùng. Đặt ngoài `role="log"` để trình đọc màn hình không đọc hết các lựa chọn mỗi khi log cập nhật.
 * Không tự lấy focus khi mở; chỉ khi người dùng chuyển câu thì focus theo câu mới.
 */
export function QuestionForm({
  questions,
  disabled,
  onAnswer,
}: {
  questions: AgentQuestion[];
  disabled: boolean;
  /** `text` goes to the api (contract 4.3); `pairs` is what the chat shows. */
  onAnswer: (text: string, pairs: AnswerPair[]) => void;
}) {
  const [answers, setAnswers] = useState<Answer[]>(() => questions.map(emptyAnswer));
  const [step, setStep] = useState(0);
  const baseId = useId();
  const stepRef = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const last = questions.length - 1;
  const current = Math.min(step, last);
  const question = questions[current];

  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );

  // Focus follows a step change the user made, never the first render.
  useEffect(() => {
    if (moved.current) stepRef.current?.focus();
  }, [current]);

  function goTo(i: number) {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    moved.current = true;
    setStep(Math.max(0, Math.min(i, last)));
  }

  const update = (i: number, change: (a: Answer) => Answer) =>
    setAnswers((prev) => prev.map((a, j) => (j === i ? change(a) : a)));

  function choose(i: number, q: AgentQuestion, option: string) {
    if (disabled) return;
    const pressed = answers[i]?.chosen.includes(option) ?? false;
    update(i, (a) => {
      if (q.multiple) {
        return {
          ...a,
          chosen: pressed ? a.chosen.filter((o) => o !== option) : [...a.chosen, option],
        };
      }
      return { ...a, chosen: pressed ? [] : [option] };
    });
    // A single choice answers the question: move on, unless it was the last one or an unpick.
    if (!q.multiple && !pressed && i < last) {
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => goTo(i + 1), ADVANCE_MS);
    }
  }

  const ready = questions.some((q, i) => isAnswered(q, answers[i]));

  function submit() {
    if (disabled || !ready) return;
    onAnswer(answerText(questions, answers), answerPairs(questions, answers));
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    submit();
  }

  function onOtherKeyDown(e: React.KeyboardEvent<HTMLInputElement>) {
    // Digits typed here are text, not option shortcuts.
    e.stopPropagation();
    if (e.key !== 'Enter') return;
    // Enter lúc đang gõ dấu tiếng Việt (IME) chỉ chốt chữ. Ngoài ra Enter là "qua câu kế", và chỉ
    // gửi ở câu cuối (một ô chữ duy nhất trong form sẽ gửi form ngay nếu để mặc định).
    e.preventDefault();
    if (e.nativeEvent.isComposing) return;
    if (current < last) goTo(current + 1);
    else submit();
  }

  if (!question) return null;
  const answer = answers[current] ?? emptyAnswer();
  // Contract không hứa lựa chọn không trùng; mỗi hàng một nhãn.
  const options = [...new Set(question.options)];

  function onStepKeyDown(e: React.KeyboardEvent<HTMLDivElement>) {
    if (e.altKey || e.ctrlKey || e.metaKey || !question) return;
    const n = Number(e.key);
    const option = Number.isInteger(n) && n >= 1 && n <= KEY_OPTIONS ? options[n - 1] : undefined;
    if (option === undefined) return;
    e.preventDefault();
    choose(current, question, option);
  }

  const otherId = `${baseId}-${current}-other`;
  const titleId = `${baseId}-${current}-title`;
  const answered = isAnswered(question, answer);
  const many = questions.length > 1;

  return (
    <form className={styles.qCard} onSubmit={onSubmit} aria-label="Trả lời câu hỏi của Agent">
      <div className={styles.qHead}>
        <p id={titleId} className={styles.qTitle}>
          {question.text}
        </p>
        {many && (
          <div className={styles.pager}>
            <button
              type="button"
              className={styles.pagerBtn}
              onClick={() => goTo(current - 1)}
              disabled={current === 0}
              aria-label="Câu trước"
            >
              <Icon d={PREV} />
            </button>
            <span className={styles.pagerCount} aria-live="polite">
              <span className={appStyles.sr}>Câu </span>
              {current + 1}/{questions.length}
            </span>
            <button
              type="button"
              className={styles.pagerBtn}
              onClick={() => goTo(current + 1)}
              disabled={current === last}
              aria-label="Câu sau"
            >
              <Icon d={NEXT} />
            </button>
          </div>
        )}
      </div>

      {many && (
        <div className={styles.qProgress} aria-hidden="true">
          {questions.map((q, i) => (
            <span
              key={`${i}-${q.id}`}
              className={styles.qSeg}
              data-done={isAnswered(q, answers[i]) || undefined}
              data-current={i === current || undefined}
            />
          ))}
        </div>
      )}

      <div
        ref={stepRef}
        tabIndex={-1}
        className={styles.qStep}
        onKeyDown={onStepKeyDown}
        key={`${current}-${question.id}`}
      >
        <fieldset className={styles.qOptions} disabled={disabled} aria-labelledby={titleId}>
          {options.map((o, i) => {
            const pressed = answer.chosen.includes(o);
            return (
              <button
                key={o}
                type="button"
                className={styles.option}
                aria-pressed={pressed}
                onClick={() => choose(current, question, o)}
              >
                <span className={styles.optionKey} data-multiple={question.multiple || undefined}>
                  {pressed ? <Icon d={CHECK} size={14} /> : i < KEY_OPTIONS ? i + 1 : ''}
                </span>
                <span className={styles.optionText}>{o}</span>
              </button>
            );
          })}
          <div
            className={styles.option}
            data-other
            data-filled={answer.other.trim() !== '' || undefined}
          >
            <span className={styles.optionKey} aria-hidden="true">
              <Icon d={PEN} size={13} />
            </span>
            <label htmlFor={otherId} className={appStyles.sr}>
              Khác, tự nhập
            </label>
            <input
              id={otherId}
              type="text"
              className={styles.otherField}
              maxLength={OTHER_MAX}
              placeholder="Khác…"
              value={answer.other}
              onKeyDown={onOtherKeyDown}
              onChange={(e) => update(current, (a) => ({ ...a, other: e.target.value }))}
            />
          </div>
        </fieldset>
      </div>

      <div className={styles.qFoot}>
        <p className={styles.qHint}>
          {question.multiple ? 'Chọn được nhiều' : 'Chọn một'}
          <span className={styles.qHintKeys}> · bấm phím số để chọn nhanh</span>
        </p>
        {current < last ? (
          <button
            type="button"
            className={answered ? styles.qNext : styles.qSkip}
            onClick={() => goTo(current + 1)}
          >
            {answered ? 'Tiếp' : 'Bỏ qua'}
          </button>
        ) : (
          <button type="submit" className={styles.qNext} disabled={disabled || !ready}>
            Gửi
          </button>
        )}
      </div>
    </form>
  );
}
