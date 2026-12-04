'use client';

import type { AgentQuestion } from '@atp/shared';
import { useEffect, useId, useRef, useState } from 'react';
import { type Answer, OTHER_MAX, answerText, emptyAnswer, isAnswered } from '@/lib/agent/answers';
import styles from './chat.module.css';

/**
 * Câu hỏi lại của Agent (docs/contract/agent.md mục 3 Question, 4.3): bấm lựa chọn hoặc tự nhập ở
 * ô "Khác", rồi gửi một lần thành một tin của người dùng. Đặt ngoài `role="log"` để trình đọc màn
 * hình không đọc hết các lựa chọn mỗi khi log cập nhật.
 */
export function QuestionForm({
  questions,
  disabled,
  onAnswer,
}: {
  questions: AgentQuestion[];
  disabled: boolean;
  onAnswer: (text: string) => void;
}) {
  const [answers, setAnswers] = useState<Answer[]>(() => questions.map(emptyAnswer));
  const firstLegend = useRef<HTMLLegendElement>(null);
  const baseId = useId();

  useEffect(() => {
    firstLegend.current?.focus();
  }, []);

  const update = (i: number, change: (a: Answer) => Answer) =>
    setAnswers((prev) => prev.map((a, j) => (j === i ? change(a) : a)));

  const choose = (i: number, question: AgentQuestion, option: string) =>
    update(i, (a) => {
      const pressed = a.chosen.includes(option);
      if (question.multiple) {
        return {
          ...a,
          chosen: pressed ? a.chosen.filter((o) => o !== option) : [...a.chosen, option],
        };
      }
      return { ...a, chosen: pressed ? [] : [option] };
    });

  const ready = questions.some((q, i) => isAnswered(q, answers[i]));

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (disabled || !ready) return;
    onAnswer(answerText(questions, answers));
  }

  function onOtherKeyDown(e: React.KeyboardEvent<HTMLInputElement>) {
    // Enter lúc đang gõ dấu tiếng Việt (IME) chỉ chốt chữ, không gửi form.
    if (e.key === 'Enter' && e.nativeEvent.isComposing) e.preventDefault();
  }

  return (
    <form className={styles.questions} onSubmit={onSubmit} aria-label="Trả lời câu hỏi của Agent">
      {questions.map((q, i) => {
        const answer = answers[i] ?? emptyAnswer();
        const otherId = `${baseId}-${i}-other`;
        // Contract không hứa lựa chọn không trùng; mỗi nút một nhãn.
        const options = [...new Set(q.options)];
        return (
          <fieldset key={`${i}-${q.id}`} className={styles.question} disabled={disabled}>
            <legend ref={i === 0 ? firstLegend : undefined} tabIndex={-1} className={styles.legend}>
              {q.text}
              {q.multiple && <span className={styles.legendHint}> (chọn được nhiều)</span>}
            </legend>
            {options.length > 0 && (
              <div className={styles.chips}>
                {options.map((o) => (
                  <button
                    key={o}
                    type="button"
                    className={styles.chip}
                    aria-pressed={answer.chosen.includes(o)}
                    onClick={() => choose(i, q, o)}
                  >
                    {o}
                  </button>
                ))}
              </div>
            )}
            <div className={styles.other}>
              <label htmlFor={otherId}>Khác</label>
              <input
                id={otherId}
                type="text"
                className={styles.otherInput}
                maxLength={OTHER_MAX}
                placeholder="Tự nhập…"
                value={answer.other}
                onKeyDown={onOtherKeyDown}
                onChange={(e) => update(i, (a) => ({ ...a, other: e.target.value }))}
              />
            </div>
          </fieldset>
        );
      })}
      <button type="submit" className={styles.confirm} disabled={disabled || !ready}>
        Gửi câu trả lời
      </button>
    </form>
  );
}
