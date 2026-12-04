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

/** One answered question, in question order: what the chat shows instead of the raw text. */
export type AnswerPair = { question: string; answer: string };

/** The answered questions in order, each answer as the options and "Khác" text joined by ", ". */
export function answerPairs(
  questions: AgentQuestion[],
  answers: (Answer | undefined)[],
): AnswerPair[] {
  return questions
    .map((q, i) => ({ question: q.text, answer: parts(q, answers[i]).join(', ') }))
    .filter(({ answer }) => answer !== '');
}

/**
 * Ghép câu trả lời thành một tin `user` (docs/contract/agent.md mục 4.3): mỗi câu đã trả lời một
 * dòng `<câu hỏi>: <trả lời>`. `answers[i]` là câu trả lời của `questions[i]`.
 */
export function answerText(questions: AgentQuestion[], answers: (Answer | undefined)[]): string {
  const text = answerPairs(questions, answers)
    .map(({ question, answer }) => `${question}: ${answer}`)
    .join('\n');
  // Cắt theo code point để không tách đôi cặp surrogate của emoji.
  const chars = Array.from(text);
  return chars.length > AGENT_MESSAGE_MAX ? chars.slice(0, AGENT_MESSAGE_MAX).join('') : text;
}
