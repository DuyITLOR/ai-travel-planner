import { describe, expect, it } from 'vitest';
import { SaveKeys } from './saveKey';

// docs/contract/itineraries.md 4.2: một Idempotency-Key cho mỗi body.
describe('SaveKeys (Idempotency-Key per body)', () => {
  const body = { title: 'Cà phê', days: [{ stops: [{ placeId: 'p001' }] }] };

  it('gives the same key when Save is pressed again with the same body', () => {
    const keys = new SaveKeys();
    const first = keys.for(body);
    expect(first).toMatch(/^[0-9a-f-]{36}$/);
    expect(keys.for({ ...body })).toBe(first);
  });

  it('gives a new key once the body changed', () => {
    const keys = new SaveKeys();
    const first = keys.for(body);
    const edited = keys.for({ ...body, title: 'Trà chiều' });
    expect(edited).not.toBe(first);
    // Going back to the first body is a new save too: the api would answer 422 for the old key
    // only if that body was never saved, so a fresh key is the safe choice.
    expect(keys.for(body)).not.toBe(edited);
  });

  it('keeps keys apart between two screens', () => {
    expect(new SaveKeys().for(body)).not.toBe(new SaveKeys().for(body));
  });
});
