import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  CheckInInput,
  Notebook,
  PlaceReviews,
  Review,
  ReviewInput,
  SavedPlace,
  Visit,
} from './notebook';

const contract = readFileSync(
  new URL('../../../docs/contract/notebook.md', import.meta.url),
  'utf8',
);

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(heading: string): unknown {
  const from = contract.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(contract.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? 'null');
}

describe('ví dụ trong contract (docs/contract/notebook.md mục 3)', () => {
  it('SavedPlace, Visit, Review và PlaceReviews đều parse được', () => {
    const saved = SavedPlace.parse(exampleAfter('### 3.1 SavedPlace'));
    const visit = Visit.parse(exampleAfter('### 3.2 Visit'));
    expect(visit.review?.rating).toBe(4);
    expect(Review.parse(exampleAfter('### 3.3 Review')).body).toContain('chill');
    const reviews = PlaceReviews.parse(exampleAfter('### 3.4 PlaceReviews'));
    expect(reviews.average).toBe(4.5);
    expect(reviews.reviews[0]?.author.displayName).toBe('Linh');
    expect(Notebook.parse({ saved: [saved], visits: [visit] }).visits).toHaveLength(1);
  });

  it('nhận average null khi chưa có review', () => {
    expect(PlaceReviews.parse({ average: null, count: 0, reviews: [] }).average).toBeNull();
  });

  it('bỏ qua trường lạ (mục 5)', () => {
    const v = Visit.parse({
      placeId: 'p001',
      visitedAt: '2026-12-11T00:00:00.000Z',
      note: null,
      review: null,
      mood: 'vui',
    });
    expect(v.review).toBeNull();
  });

  it('từ chối rating 0, 6 và 2.5', () => {
    for (const rating of [0, 6, 2.5]) {
      expect(Review.safeParse({ rating, body: null, updatedAt: 'x' }).success).toBe(false);
    }
  });
});

describe('form check-in và review', () => {
  it('ghi chú trống thành null, tối đa 200 ký tự', () => {
    expect(CheckInInput.parse({ placeId: 'p001', note: '   ' }).note).toBeNull();
    expect(CheckInInput.safeParse({ placeId: 'p001', note: 'a'.repeat(201) }).success).toBe(false);
  });

  it('xuống dòng CRLF của textarea thành \\n, từ chối NUL và ký tự điều khiển khác', () => {
    expect(CheckInInput.parse({ placeId: 'p001', note: 'a\r\n\tb' }).note).toBe('a\n\tb');
    for (const note of ['a\u0000b', 'a\u0007b', 'a\u000bb', 'a\u0085b']) {
      expect(CheckInInput.safeParse({ placeId: 'p001', note }).success).toBe(false);
    }
    expect(ReviewInput.safeParse({ placeId: 'p001', rating: '5', body: 'a\u0000b' }).success).toBe(
      false,
    );
  });

  it('id địa điểm chỉ dạng p001', () => {
    expect(CheckInInput.safeParse({ placeId: '../p001', note: null }).success).toBe(false);
    expect(ReviewInput.safeParse({ placeId: 'p001/x', rating: '5', body: null }).success).toBe(
      false,
    );
  });

  it('số sao 1–5 từ giá trị của form, nhận xét tối đa 500 ký tự', () => {
    expect(ReviewInput.parse({ placeId: 'p001', rating: '4', body: ' Hay ' })).toEqual({
      placeId: 'p001',
      rating: 4,
      body: 'Hay',
    });
    for (const rating of ['0', '6', '2.5', '', 'x']) {
      expect(ReviewInput.safeParse({ placeId: 'p001', rating, body: null }).success).toBe(false);
    }
    expect(
      ReviewInput.safeParse({ placeId: 'p001', rating: '5', body: 'a'.repeat(501) }).success,
    ).toBe(false);
  });
});
