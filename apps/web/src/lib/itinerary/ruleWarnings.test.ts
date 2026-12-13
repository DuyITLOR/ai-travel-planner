import { describe, expect, it } from 'vitest';
import { checkedRulesLine, rainUnchecked } from './ruleWarnings';

describe('rain-unchecked (docs/contract/agent.md 4.5, itineraries.md 3.2 "Luật mưa")', () => {
  it('chỉ rain-unchecked làm lịch thành chưa kiểm tra mưa; mã lạ và danh sách rỗng thì không', () => {
    expect(rainUnchecked([])).toBe(false);
    expect(rainUnchecked([{ rule: 'heat-unchecked' }])).toBe(false);
    expect(rainUnchecked([{ rule: 'heat-unchecked' }, { rule: 'rain-unchecked' }])).toBe(true);
  });

  it('dòng "đạt mọi luật" chỉ nhắc tới mưa khi luật mưa đã chạy', () => {
    expect(checkedRulesLine([])).toBe(
      'Giờ mở cửa · không chồng giờ · đường đi xe máy · mưa ở điểm ngoài trời · ngân sách',
    );
    const line = checkedRulesLine([{ rule: 'rain-unchecked' }]);
    expect(line).not.toContain('mưa');
    expect(line).toBe('Giờ mở cửa · không chồng giờ · đường đi xe máy · ngân sách');
  });
});
