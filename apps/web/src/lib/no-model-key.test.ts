// PA#4, fixed rule 5: keys stay in the backend. Next.js inlines every NEXT_PUBLIC_* variable into the
// browser bundle, so the web code must never name the model gateway, the database or a server-only
// key, and the only public variables are the ones below (the Supabase anon key is public by design:
// row-level security, not the key, guards the data).
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const SRC = fileURLToPath(new URL('..', import.meta.url));
const THIS_FILE = fileURLToPath(import.meta.url);

const PUBLIC_ALLOWED = new Set([
  'NEXT_PUBLIC_API_URL',
  'NEXT_PUBLIC_MAP_STYLE_URL',
  'NEXT_PUBLIC_SITE_URL',
  'NEXT_PUBLIC_SUPABASE_ANON_KEY',
  'NEXT_PUBLIC_SUPABASE_URL',
]);

// Text that never appears in the web code, comments included.
const SERVER_ONLY = [
  'LLM_GATEWAY',
  'generativelanguage.googleapis.com',
  'SUPABASE_JWT_SECRET',
  'AIza', // the prefix of a Google API key
];

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    return /\.(ts|tsx|js|mjs)$/.test(name) && path !== THIS_FILE ? [path] : [];
  });
}

describe('the web code holds no model key', () => {
  const files = sources(SRC);

  it('reads some source files', () => {
    expect(files.length).toBeGreaterThan(20);
  });

  it('never names the model gateway, the database or a server-only key', () => {
    const found = files.flatMap((f) => {
      const text = readFileSync(f, 'utf8');
      return SERVER_ONLY.filter((s) => text.includes(s)).map((s) => `${f}: ${s}`);
    });
    expect(found).toEqual([]);
  });

  it('reads only the public variables from the environment', () => {
    const read = new Set(
      files.flatMap((f) =>
        [...readFileSync(f, 'utf8').matchAll(/process\.env(?:\.([A-Z0-9_]+)|\[)/g)].map(
          (m) => m[1] ?? 'process.env[...]',
        ),
      ),
    );
    expect([...read].filter((n) => !PUBLIC_ALLOWED.has(n))).toEqual([]);
  });

  it('uses only the public variables it is allowed to', () => {
    const names = new Set(
      files.flatMap((f) => readFileSync(f, 'utf8').match(/NEXT_PUBLIC_[A-Z0-9_]+/g) ?? []),
    );
    // `NEXT_PUBLIC_SUPABASE_` is a prefix the config builds the two Supabase names from.
    const unexpected = [...names].filter(
      (n) => !PUBLIC_ALLOWED.has(n) && n !== 'NEXT_PUBLIC_SUPABASE_',
    );
    expect(unexpected).toEqual([]);
  });
});
