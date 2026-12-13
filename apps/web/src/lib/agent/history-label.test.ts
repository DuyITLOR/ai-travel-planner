import { describe, expect, it } from 'vitest';
import { historyLabel } from './history';

describe('historyLabel', () => {
  it('drops the words every Lịch trình form message opens with', () => {
    expect(
      historyLabel('Lập lịch đi chơi TP.HCM ngày 2026-12-05 (Thứ Bảy), từ 09:00 đến 21:00'),
    ).toBe('Ngày 2026-12-05 (Thứ Bảy), từ 09:00 đến 21:00');
  });

  it('keeps a free-text title as it is', () => {
    expect(historyLabel('Ăn vặt Quận 1, 2 người')).toBe('Ăn vặt Quận 1, 2 người');
    expect(historyLabel('lập lịch đi chơi TP.HCM ngày mai')).toBe(
      'lập lịch đi chơi TP.HCM ngày mai',
    );
  });

  it('keeps the title when nothing follows the opening words', () => {
    expect(historyLabel('Lập lịch đi chơi TP.HCM ')).toBe('Lập lịch đi chơi TP.HCM ');
    expect(historyLabel('Lập lịch đi chơi TP.HCM    ')).toBe('Lập lịch đi chơi TP.HCM    ');
  });
});
