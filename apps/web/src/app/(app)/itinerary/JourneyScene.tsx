import { CloudsFarLayer, CloudsNearLayer, PlaneLayer } from './FlyScene';
import styles from './itinerary.module.css';
import { SceneFrame, CarLayer, StreetLayer } from './RideScene';

/**
 * Hành trình lặp cho màn chờ Agent chấm điểm (tối đa khoảng 2 phút): máy bay bay qua mây, chúi xuống
 * hạ cánh trong lúc máy quay lia xuống phố, xe hơi phóng vào chạy một đoạn rồi vụt đi, máy quay lia
 * lên trời và máy bay bay vào lại. Mỗi lớp nằm trong một `<g>` không có `transform` riêng để CSS
 * điều khiển; các chuyển động nhỏ (mây trôi, bánh quay) vẫn chạy bên trong.
 */
export function JourneyScene() {
  return (
    <SceneFrame>
      <g className={styles.jSky}>
        <CloudsFarLayer />
        <g className={styles.jPlane}>
          <PlaneLayer />
        </g>
        <CloudsNearLayer />
      </g>
      <g className={styles.jGround}>
        <StreetLayer />
        <g className={styles.jCar}>
          <CarLayer />
        </g>
      </g>
    </SceneFrame>
  );
}
