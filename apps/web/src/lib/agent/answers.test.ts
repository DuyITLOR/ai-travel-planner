import { AGENT_MESSAGE_MAX, type AgentQuestion } from '@atp/shared';
import { describe, expect, it } from 'vitest';
import { answerPairs, answerText, isAnswered } from './answers';

const people: AgentQuestion = {
  id: 'people',
  text: 'Nhóm bạn đi mấy người?',
  options: ['1 người', '2 người', '4 người', '6 người'],
  multiple: false,
};
const likes: AgentQuestion = {
  id: 'q1',
  text: 'Bạn thích gì?',
  options: ['Bảo tàng', 'Cà phê', 'Chợ'],
  multiple: true,
};

describe('answerText', () => {
  it('one chosen option is one line "<question>: <answer>"', () => {
    expect(answerText([people], [{ chosen: ['4 người'], other: '' }])).toBe(
      'Nhóm bạn đi mấy người?: 4 người',
    );
  });

  it('several options keep the order of the options, then what was typed', () => {
    expect(answerText([likes], [{ chosen: ['Chợ', 'Bảo tàng'], other: '  phố đi bộ ' }])).toBe(
      'Bạn thích gì?: Bảo tàng, Chợ, phố đi bộ',
    );
  });

  it('only typed text is an answer too, one line per answered question', () => {
    expect(
      answerText(
        [people, likes],
        [
          { chosen: [], other: '3 người' },
          { chosen: ['Cà phê'], other: '' },
        ],
      ),
    ).toBe('Nhóm bạn đi mấy người?: 3 người\nBạn thích gì?: Cà phê');
  });

  it('leaves out a question with no answer, or only spaces', () => {
    const answers = [
      { chosen: [], other: '   ' },
      { chosen: ['Cà phê'], other: '' },
    ];
    expect(isAnswered(people, answers[0])).toBe(false);
    expect(isAnswered(people, undefined)).toBe(false);
    expect(answerText([people, likes], answers)).toBe('Bạn thích gì?: Cà phê');
    expect(answerText([people], [])).toBe('');
  });

  it('an option the question does not have is ignored', () => {
    expect(answerText([people], [{ chosen: ['100 người'], other: '' }])).toBe('');
  });

  it('line breaks in the typed text become one space', () => {
    expect(answerText([likes], [{ chosen: [], other: 'chợ\nđêm\r\n\tquận 5' }])).toBe(
      'Bạn thích gì?: chợ đêm quận 5',
    );
  });

  it('cuts at 2000 code points without splitting an emoji', () => {
    const long: AgentQuestion = { ...people, text: `${'a'.repeat(AGENT_MESSAGE_MAX - 1)}😀😀` };
    const text = answerText([long], [{ chosen: ['1 người'], other: '' }]);
    expect(Array.from(text)).toHaveLength(AGENT_MESSAGE_MAX);
    expect(text).toBe(`${'a'.repeat(AGENT_MESSAGE_MAX - 1)}😀`);
  });
});

describe('answerPairs', () => {
  it('lists the answered questions in question order, the same answers as the text', () => {
    const answers = [
      { chosen: [], other: '' },
      { chosen: ['Chợ', 'Bảo tàng'], other: ' phố\nđi bộ ' },
    ];
    expect(answerPairs([people, likes], answers)).toEqual([
      { question: 'Bạn thích gì?', answer: 'Bảo tàng, Chợ, phố đi bộ' },
    ]);
    expect(answerText([people, likes], answers)).toBe('Bạn thích gì?: Bảo tàng, Chợ, phố đi bộ');
  });

  it('nothing answered is an empty list', () => {
    expect(answerPairs([people], [{ chosen: ['100 người'], other: '  ' }])).toEqual([]);
  });
});
