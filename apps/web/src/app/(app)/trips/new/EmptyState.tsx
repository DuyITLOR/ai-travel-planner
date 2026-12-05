import styles from './chat.module.css';

const SUGGESTIONS = [
  { title: 'Bảo tàng và cà phê', text: 'Mai 4 người, 9h–21h, 500k/người, bảo tàng + cà phê' },
  { title: 'Ăn vặt Quận 1', text: 'Ăn vặt Quận 1, 2 người, 300k/người' },
  { title: 'Đi chơi cùng bé', text: 'Thứ Bảy đưa bé đi chơi, 2 lớn 1 nhỏ' },
  { title: 'Tối trên rooftop', text: 'Tối đi rooftop, 4 người, 1 triệu/người' },
];

/**
 * Màn hình đầu khi chưa có tin nào: lời chào và gợi ý. Bấm gợi ý chỉ điền vào ô chat, không gửi;
 * ô chat là ô duy nhất ở chân trang, CSS đặt nó giữa lời chào và gợi ý trên máy tính.
 */
export function EmptyState({ onPick }: { onPick: (text: string) => void }) {
  return (
    <div className={styles.empty}>
      <div className={styles.greeting}>
        <h2 className={styles.greetingTitle}>Hôm nay bạn muốn đi đâu?</h2>
        <p className={styles.greetingSub}>
          Kể ngày đi, khung giờ, số người, mức chi mỗi người và bạn thích gì.
        </p>
      </div>
      <ul className={styles.suggestions} aria-label="Gợi ý">
        {SUGGESTIONS.map((s) => (
          <li key={s.title}>
            <button type="button" className={styles.suggestion} onClick={() => onPick(s.text)}>
              <span className={styles.suggestionTitle}>{s.title}</span>
              <span className={styles.suggestionText}>{s.text}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
