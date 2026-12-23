# Kiểm thử F1: Đăng nhập và hồ sơ

Ngày 23/12/2026, commit `bbef1e8`. 7 ca: 6 đạt, 1 đạt một phần, 0 lỗi.
Bấm tên video để xem ngay trên GitHub. Bản đầy đủ là `report.html` (tải thư mục về rồi mở).

| Ca    | Nội dung                               | Thử ở đâu | Kết quả      | Video                        |
| ----- | -------------------------------------- | --------- | ------------ | ---------------------------- |
| F1-01 | Đăng ký tài khoản mới                  | Local     | Đạt          | [F1-01.mp4](videos/F1-01.mp4) |
| F1-02 | Đăng ký với mật khẩu dưới 8 ký tự      | Local     | Đạt          | [F1-02.mp4](videos/F1-02.mp4) |
| F1-03 | Đăng nhập sai mật khẩu                 | Local     | Đạt          | [F1-03.mp4](videos/F1-03.mp4) |
| F1-04 | Tiếp tục với Google                    | Web thật  | Đạt một phần | [F1-04.mp4](videos/F1-04.mp4) |
| F1-05 | Mở `/notebook` khi chưa đăng nhập      | Local     | Đạt          | [F1-05.mp4](videos/F1-05.mp4) |
| F1-06 | Lưu hồ sơ du lịch                      | Local     | Đạt          | [F1-06.mp4](videos/F1-06.mp4) |
| F1-07 | Đổi tên, giới thiệu và ảnh đại diện    | Local     | Đạt          | [F1-07.mp4](videos/F1-07.mp4) |

"Local" là bản chạy trên máy với database riêng. Các ca này chưa chạy lại trên web thật.

F1-04 còn thiếu: hoàn tất đăng nhập Google, và bấm Huỷ trên chính trang của Google.

## Lỗi nhỏ thấy thêm

1. Giới thiệu có chuỗi dài không dấu cách thì chữ tràn khỏi khung hồ sơ.
2. Đăng bài ở Cộng đồng thì console báo lỗi React; bài vẫn đăng được.
3. Đổi tên xong rồi chuyển trang thì góc phải trên hiện tên cũ trong chốc lát.
