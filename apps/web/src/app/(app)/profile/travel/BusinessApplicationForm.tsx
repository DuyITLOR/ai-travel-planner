'use client';

import { ADMIN_NOTE_MAX, BUSINESS_CONTACT_MAX, BUSINESS_NAME_MAX } from '@atp/shared';
import { useActionState, useId } from 'react';
import { type BusinessApplicationState, applyBusiness } from '@/lib/business/actions';
import styles from './business.module.css';

export type BusinessApplicationValues = {
  businessName: string;
  contact: string;
  detail: string;
  placeId: string;
};

/**
 * Form xin làm tài khoản doanh nghiệp (docs/contract/admin.md mục 4.2). Lỗi thì giữ chữ đã nhập
 * (`defaultValue` lấy từ state, React đặt lại form về đó sau action).
 */
export function BusinessApplicationForm({
  initial,
  places,
  submitLabel,
}: {
  initial: BusinessApplicationValues;
  places: { id: string; name: string; district: string }[];
  submitLabel: string;
}) {
  const [state, action, pending] = useActionState<BusinessApplicationState, FormData>(
    applyBusiness,
    {},
  );
  const base = useId();
  const ids = {
    businessName: `${base}-name`,
    contact: `${base}-contact`,
    detail: `${base}-detail`,
    placeId: `${base}-place`,
  };
  const values = state.values ?? initial;
  const fe = state.fieldErrors ?? {};
  const errorOf = (f: keyof BusinessApplicationValues) =>
    fe[f] ? (
      <p id={`${ids[f]}-error`} className={styles.fieldError}>
        {fe[f]}
      </p>
    ) : null;
  const describedBy = (f: keyof BusinessApplicationValues) =>
    fe[f] ? `${ids[f]}-error` : undefined;

  return (
    <form action={action} className={styles.form} noValidate>
      <div className={styles.field}>
        <label htmlFor={ids.businessName}>Tên doanh nghiệp</label>
        <input
          id={ids.businessName}
          name="businessName"
          required
          maxLength={BUSINESS_NAME_MAX}
          defaultValue={values.businessName}
          className={styles.input}
          aria-invalid={Boolean(fe.businessName)}
          aria-describedby={describedBy('businessName')}
        />
        {errorOf('businessName')}
      </div>
      <div className={styles.field}>
        <label htmlFor={ids.contact}>Liên hệ (số điện thoại, email hay trang web)</label>
        <input
          id={ids.contact}
          name="contact"
          required
          maxLength={BUSINESS_CONTACT_MAX}
          defaultValue={values.contact}
          className={styles.input}
          aria-invalid={Boolean(fe.contact)}
          aria-describedby={describedBy('contact')}
        />
        {errorOf('contact')}
      </div>
      <div className={styles.field}>
        <label htmlFor={ids.detail}>Giới thiệu ngắn (không bắt buộc)</label>
        <textarea
          id={ids.detail}
          name="detail"
          rows={3}
          maxLength={ADMIN_NOTE_MAX}
          defaultValue={values.detail}
          className={styles.input}
          aria-invalid={Boolean(fe.detail)}
          aria-describedby={describedBy('detail')}
        />
        {errorOf('detail')}
      </div>
      <div className={styles.field}>
        <label htmlFor={ids.placeId}>Địa điểm của doanh nghiệp (không bắt buộc)</label>
        <select
          id={ids.placeId}
          name="placeId"
          defaultValue={values.placeId}
          className={styles.input}
          aria-invalid={Boolean(fe.placeId)}
          aria-describedby={describedBy('placeId')}
        >
          <option value="">Không gắn địa điểm</option>
          {places.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} · {p.district}
            </option>
          ))}
        </select>
        {errorOf('placeId')}
      </div>
      {state.error && (
        <p role="alert" className={styles.error}>
          {state.error}
        </p>
      )}
      <button type="submit" className={styles.submit} disabled={pending}>
        {pending ? 'Đang gửi…' : submitLabel}
      </button>
    </form>
  );
}
