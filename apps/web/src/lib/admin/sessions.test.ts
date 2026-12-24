import { describe, expect, it } from 'vitest';
import { formatElapsed, formatMedian, formatRatio, modeLabel, parseSessionHours } from './sessions';

describe('admin plan sessions (admin.md 5.17)', () => {
  it('reads ?hours like the api: 1 to 168, anything else is 24', () => {
    expect(parseSessionHours('6')).toBe(6);
    expect(parseSessionHours('168')).toBe(168);
    for (const bad of [undefined, '', '0', '169', '1.5', '-1', '1e2', ['6']]) {
      expect(parseSessionHours(bad)).toBe(24);
    }
  });

  it('writes elapsed time in minutes and seconds, and a session not saved as a dash', () => {
    expect(formatElapsed(null)).toBe('—');
    expect(formatElapsed(45_200)).toBe('45 giây');
    expect(formatElapsed(192_333)).toBe('3 phút 12 giây');
    expect(formatElapsed(120_000)).toBe('2 phút');
  });

  it('writes medians and the ratio, with a dash when a mode has no saved session', () => {
    expect(formatMedian(null)).toBe('—');
    expect(formatMedian(192.333)).toBe('192,3 giây');
    expect(formatRatio(null).value).toBe('—');
    expect(formatRatio(0.47)).toEqual({
      value: '0,47 lần',
      hint: 'Lập với Agent nhanh hơn tự xếp 53%',
    });
    expect(formatRatio(1.5).hint).toBe('Lập với Agent chậm hơn tự xếp 50%');
  });

  it('labels the known modes and shows an unknown one as it is', () => {
    expect(modeLabel('agent')).toBe('Agent');
    expect(modeLabel('manual')).toBe('Tự xếp');
    expect(modeLabel(null)).toBe('Chưa lưu');
    expect(modeLabel('voice')).toBe('voice');
  });
});
