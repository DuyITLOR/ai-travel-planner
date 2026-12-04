import { AGENT_MESSAGE_MAX, type AgentQuestion } from '@atp/shared';

/** Câu trả lời cho một câu hỏi: các lựa chọn đã bấm và chữ tự nhập ở ô "Khác". */
export type Answer = { chosen: string[]; other: string };

/** Giới hạn ô "Khác"; cùng với giới hạn của Question, một tin trả lời luôn dưới `AGENT_MESSAGE_MAX`. */
export const OTHER_MAX = 60;

export const emptyAnswer = (): Answer => ({ chosen: [], other: '' });

/** Xuống dòng trong ô tự nhập sẽ làm vỡ dạng mỗi câu một dòng, nên gộp mọi khoảng trắng. */
const oneLine = (s: string) => s.replace(/\s+/g, ' ').trim();

function parts(question: AgentQuestion, answer: Answer | undefined): string[] {
  if (!answer) return [];
  const chosen = question.options.filter((o) => answer.chosen.includes(o));
  const other = oneLine(answer.other);
  return other === '' ? chosen : [...chosen, other];
}

export function isAnswered(question: AgentQuestion, answer: Answer | undefined): boolean {
  return parts(question, answer).length > 0;
}

/**
 * Ghép câu trả lời thành một tin `user` (docs/contract/agent.md mục 4.3): mỗi câu đã trả lời một
 * dòng `<câu hỏi>: <trả lời>`. `answers[i]` là câu trả lời của `questions[i]`.
 */
export function answerText(questions: AgentQuestion[], answers: (Answer | undefined)[]): string {
  const text = questions
    .map((q, i) => ({ q, given: parts(q, answers[i]) }))
    .filter(({ given }) => given.length > 0)
    .map(({ q, given }) => `${q.text}: ${given.join(', ')}`)
    .join('\n');
  // Cắt theo code point để không tách đôi cặp surrogate của emoji.
  const chars = Array.from(text);
  return chars.length > AGENT_MESSAGE_MAX ? chars.slice(0, AGENT_MESSAGE_MAX).join('') : text;
}
