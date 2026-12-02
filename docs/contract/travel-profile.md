# Hồ sơ du lịch (`/me/travel-profile`) — contract, version 1

Hồ sơ du lịch của một người (F1): sở thích, nhịp đi, mức chi thường cho một ngày, thời gian thường rảnh.
Người dùng sửa ở trang `/profile/travel`; Agent (F5) và tìm bạn đồng hành (F8) đọc về sau.
Hồ sơ là **riêng tư**: mỗi người chỉ đọc và ghi hồ sơ của chính mình. api chạy mọi truy vấn dưới quyền của
người gọi (vai trò `authenticated` của Postgres kèm `sub` của token), nên RLS và quyền cột trong
`supabase/migrations/*_create_travel_profiles.sql` vẫn là lớp chặn cuối.
Test: `apps/api/tests/travel_profile_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Thời điểm là chuỗi RFC 3339 theo UTC, có mili giây, kết thúc bằng `Z`
  (vd `2026-12-02T03:15:20.123Z`).
- Cả hai endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body của `PUT`: `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số như
  `; charset=utf-8`), tối đa 16 KiB (16384 byte), là một object.
- Người gọi luôn là `sub` của token. Không có id người dùng trên đường dẫn hay trong body.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                   | When                                                                                                   | Extra member                                                                                   |
| ------------------------ | ------ | ----------------------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON          | body của `PUT` không phải JSON hợp lệ (kể cả body rỗng)                                                |                                                                                                |
| `validation`             | 400    | Invalid request         | body của `PUT` sai luật ở mục 4.2                                                                      | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body |
| `unauthenticated`        | 401    | Authentication required | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`         |                                                                                                |
| `profile-not-found`      | 404    | Profile not found       | chỉ `PUT`: tài khoản chưa có hồ sơ người dùng (dòng `profiles`, tạo lúc đăng ký) để gắn hồ sơ du lịch  |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed      | method khác `GET`, `HEAD`, `PUT`. Kèm header `Allow: GET, HEAD, PUT`                                   |                                                                                                |
| `body-too-large`         | 413    | Request body too large  | body của `PUT` lớn hơn 16 KiB                                                                          |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type  | `PUT` mà `Content-Type` thiếu hoặc không phải `application/json`                                       |                                                                                                |
| `internal`               | 500    | Internal error          | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                        |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable    | api chưa cấu hình database, hoặc không kết nối được                                                    |                                                                                                |

## 3. Tài nguyên: TravelProfile

```json
{
  "interests": ["culture", "street_food", "cafe"],
  "pace": "moderate",
  "dailyBudget": "300k_500k",
  "freeTimes": ["saturday", "sunday"],
  "updatedAt": "2026-12-02T03:15:20.123Z"
}
```

| Trường        | Luật                                                                                                                                                                                                                                         |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `interests`   | mảng tag sở thích, không trùng, luôn theo thứ tự: `history`, `culture`, `art`, `architecture`, `religion`, `nature`, `photography`, `food`, `street_food`, `cafe`, `nightlife`, `shopping`, `entertainment`, `local_life`, `family`, `music`, `view`. Đây là bộ tag của `places.interests` (`data/README.md`). Có thể rỗng |
| `pace`        | nhịp đi: `relaxed` (3–4 điểm/ngày), `moderate` (5–6), `packed` (7 trở lên), hoặc `null` khi chưa chọn                                                                                                                                         |
| `dailyBudget` | mức chi thường cho một ngày, một người: `under_300k`, `300k_500k`, `500k_1m`, `over_1m`, hoặc `null` khi chưa chọn. Là **mã khoảng**, không phải số tiền; không dùng để tính chi phí                                                          |
| `freeTimes`   | mảng thời gian thường rảnh, không trùng, luôn theo thứ tự: `weekday_evening`, `saturday`, `sunday`. Có thể rỗng                                                                                                                              |
| `updatedAt`   | lần lưu gần nhất, do server đặt. `null` khi người này chưa lưu hồ sơ lần nào                                                                                                                                                                 |

Hồ sơ chưa lưu lần nào:
`{ "interests": [], "pace": null, "dailyBudget": null, "freeTimes": [], "updatedAt": null }`.

## 4. Endpoint

### 4.1 `GET /me/travel-profile` — đọc hồ sơ của người gọi

`200`: TravelProfile. Người chưa lưu lần nào vẫn nhận `200` với hồ sơ rỗng ở mục 3 (không phải `404`),
kể cả khi tài khoản chưa có dòng `profiles`.

### 4.2 `PUT /me/travel-profile` — thay toàn bộ hồ sơ của người gọi

Body là một object có **đủ bốn trường**:

| Trường        | Luật                                                                                                              | `pointer` khi sai                                  |
| ------------- | ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| `interests`   | mảng; mỗi phần tử là một tag ở mục 3. Phần tử lặp lại được gộp làm một. Thứ tự gửi lên không quan trọng           | `/interests`, hoặc `/interests/<chỉ số>` cho từng phần tử sai |
| `pace`        | `null` hoặc một mã nhịp đi ở mục 3                                                                                | `/pace`                                            |
| `dailyBudget` | `null` hoặc một mã mức chi ở mục 3                                                                                | `/dailyBudget`                                     |
| `freeTimes`   | mảng; mỗi phần tử là một mã ở mục 3. Phần tử lặp lại được gộp làm một                                             | `/freeTimes`, hoặc `/freeTimes/<chỉ số>`           |

Trường thiếu là `validation` với `detail` "is required" (không có giá trị mặc định: `PUT` thay cả hồ sơ).
Body không phải object là `validation` với `pointer` `""`. Mọi chỗ sai được báo cùng lúc, theo thứ tự trường
trong bảng. Trường khác bị bỏ qua, kể cả `updatedAt` và `userId`: server đặt.

Thứ tự kiểm tra:

1. Đăng nhập → `401 unauthenticated`
2. `Content-Type` → `415 unsupported-media-type`
3. Kích thước → `413 body-too-large`
4. JSON → `400 invalid-json`
5. Các trường → `400 validation`
6. Tài khoản có hồ sơ người dùng → `404 profile-not-found`

`200`: TravelProfile vừa lưu, `updatedAt` là thời điểm lưu. Gửi lại cùng body cho cùng `interests`, `pace`,
`dailyBudget`, `freeTimes` (chỉ `updatedAt` mới hơn), nên client thử lại được mà không cần `Idempotency-Key`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào TravelProfile, thêm tag sở thích, mã nhịp đi, mã mức chi, mã thời gian rảnh
hay `type` lỗi. Client bỏ qua trường lạ, hiện được mã lạ, và xử lý `type` lạ theo `status`.
