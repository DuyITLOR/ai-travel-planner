'use client';

import type { ReactNode } from 'react';
import { INVITE_DIALOG_ID } from './InviteDialog';

/** Nút icon mở hộp mời (`InviteDialog`, render một lần trên trang). */
export function InviteTrigger({
  className,
  label,
  children,
}: {
  className: string | undefined;
  /** Tên của nút cho trình đọc màn hình, cũng hiện khi rê chuột. */
  label: string;
  children: ReactNode;
}) {
  function open() {
    const dialog = document.getElementById(INVITE_DIALOG_ID);
    if (dialog instanceof HTMLDialogElement) dialog.showModal();
  }
  return (
    <button
      type="button"
      className={className}
      aria-label={label}
      title={label}
      aria-haspopup="dialog"
      onClick={open}
    >
      {children}
    </button>
  );
}
