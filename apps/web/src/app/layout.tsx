import type { Metadata, Viewport } from 'next';
import type { ReactNode } from 'react';
import './globals.css';

export const metadata: Metadata = {
  title: 'AI Travel Planner',
  description: 'Lập lịch trình du lịch TP.HCM bằng AI, kèm chia sẻ và review địa điểm.',
};

// Nội dung tràn dưới tai thỏ/thanh home (env(safe-area-inset-*) bù lại); bàn phím ảo co trang lại
// thay vì đè lên ô chat.
export const viewport: Viewport = {
  viewportFit: 'cover',
  interactiveWidget: 'resizes-content',
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="vi">
      <body>{children}</body>
    </html>
  );
}
