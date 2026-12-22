import type { Application } from '@atp/shared';
import { BusinessApplicationForm, type BusinessApplicationValues } from './BusinessApplicationForm';
import styles from './business.module.css';

const dateTime = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

function formatDate(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dateTime.format(d);
}

const EMPTY: BusinessApplicationValues = { businessName: '', contact: '', detail: '', placeId: '' };

/**
 * Khối "Tài khoản doanh nghiệp" của trang hồ sơ (docs/contract/admin.md mục 4): đã là doanh nghiệp
 * thì không có gì để xin; đơn đang chờ thì báo chờ; bị từ chối thì hiện lý do và cho nộp lại.
 * `application` là `undefined` khi không tải được đơn.
 */
export function BusinessAccount({
  isVerifiedBusiness,
  application,
  places,
}: {
  isVerifiedBusiness: boolean;
  application: Application | null | undefined;
  places: { id: string; name: string; district: string }[];
}) {
  return (
    <section aria-labelledby="business-account" className={styles.section}>
      <h2 id="business-account" className={styles.title}>
        Tài khoản doanh nghiệp
      </h2>
      <Body isVerifiedBusiness={isVerifiedBusiness} application={application} places={places} />
    </section>
  );
}

function Body({
  isVerifiedBusiness,
  application,
  places,
}: {
  isVerifiedBusiness: boolean;
  application: Application | null | undefined;
  places: { id: string; name: string; district: string }[];
}) {
  if (isVerifiedBusiness) {
    return (
      <p className={styles.ok}>
        Tài khoản của bạn là doanh nghiệp đã duyệt. Khi đăng bài ở Cộng đồng, chọn loại “Quảng bá”;
        bài quảng bá hiện với mọi người sau khi admin duyệt.
      </p>
    );
  }
  if (application === undefined) {
    return (
      <p role="alert" className={styles.error}>
        Chưa tải được đơn doanh nghiệp của bạn. Thử tải lại trang sau ít phút.
      </p>
    );
  }
  if (application?.status === 'pending') {
    return (
      <p className={styles.pending}>
        Đơn “{application.businessName}” gửi ngày {formatDate(application.createdAt)} đang chờ admin
        duyệt. Duyệt xong, bạn đăng được bài quảng bá ở Cộng đồng.
      </p>
    );
  }
  if (application?.status === 'rejected') {
    return (
      <>
        <div className={styles.rejected}>
          <p className={styles.rejectedTitle}>Đơn “{application.businessName}” bị từ chối.</p>
          {application.reviewNote && (
            <p className={styles.reason}>Lý do: {application.reviewNote}</p>
          )}
          <p>Sửa lại thông tin rồi nộp đơn mới.</p>
        </div>
        <BusinessApplicationForm
          initial={{
            businessName: application.businessName,
            contact: application.contact,
            detail: application.detail ?? '',
            placeId: application.placeId ?? '',
          }}
          places={places}
          submitLabel="Nộp lại đơn"
        />
      </>
    );
  }
  return (
    <>
      <p className={styles.lead}>
        Quán, cửa hàng hay dịch vụ du lịch có thể xin tài khoản doanh nghiệp để đăng bài quảng bá ở
        Cộng đồng. Admin xem đơn và liên hệ với bạn nếu cần.
      </p>
      <BusinessApplicationForm initial={EMPTY} places={places} submitLabel="Gửi đơn" />
    </>
  );
}
