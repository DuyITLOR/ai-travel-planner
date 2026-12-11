import { describe, expect, it } from 'vitest';
import { parseSidebarState } from './sidebar';

describe('parseSidebarState', () => {
  it('reads the collapsed value', () => {
    expect(parseSidebarState('collapsed')).toBe('collapsed');
  });

  it('treats a missing or unknown cookie as expanded', () => {
    for (const v of [undefined, '', 'expanded', 'COLLAPSED', 'collapsed ', '<script>']) {
      expect(parseSidebarState(v)).toBe('expanded');
    }
  });
});
