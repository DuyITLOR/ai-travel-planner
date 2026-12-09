import { describe, expect, it } from 'vitest';
import { placeImageUrl } from './images';

const BASE = 'https://x.supabase.co';

describe('placeImageUrl', () => {
  it('maps a dataset path to the public bucket URL', () => {
    expect(placeImageUrl(BASE, 'images/p001_1.jpg')).toBe(
      'https://x.supabase.co/storage/v1/object/public/place-images/p001_1.jpg',
    );
  });

  it('drops a trailing slash of the Supabase URL', () => {
    expect(placeImageUrl(`${BASE}/`, 'images/p150_3.jpg')).toBe(
      'https://x.supabase.co/storage/v1/object/public/place-images/p150_3.jpg',
    );
  });

  it('rejects paths that are not a dataset photo', () => {
    for (const bad of [
      '',
      'p001_1.jpg',
      'images/../post-images/a.jpg',
      'images/p001_1.jpg?x=1',
      'images/p1_1.jpg',
      'images/p001_1.png',
      'https://evil.example/images/p001_1.jpg',
    ]) {
      expect(placeImageUrl(BASE, bad)).toBeNull();
    }
  });

  it('returns null without a file or a Supabase URL', () => {
    expect(placeImageUrl(BASE, null)).toBeNull();
    expect(placeImageUrl(BASE, undefined)).toBeNull();
    expect(placeImageUrl('', 'images/p001_1.jpg')).toBeNull();
  });
});
