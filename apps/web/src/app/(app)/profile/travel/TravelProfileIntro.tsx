import styles from './travel.module.css';

/** Phần mở đầu của form hồ sơ. Dùng chung cho Server Component (page) và Client Component. */
export function TravelProfileIntro() {
  return (
    <div className={styles.intro}>
      <span className={styles.eyebrow}>Hồ sơ du lịch · mất khoảng 1 phút</span>
      <h1 className={styles.title}>Bạn thích đi chơi kiểu nào?</h1>
      <p className={styles.lead}>
        Agent dùng các lựa chọn này để chấm độ phù hợp của từng địa điểm. Bạn đổi lại được bất cứ
        lúc nào.
      </p>
    </div>
  );
}
