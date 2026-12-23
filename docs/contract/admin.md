# Quản trị (`/admin/*`, `/me/business-application`, `/places/{placeId}/reports`) — contract, version 1

Admin duyệt bài quảng bá, duyệt đơn xin làm tài khoản doanh nghiệp và xử lý báo cáo người dùng (F9). Người
dùng xin làm doanh nghiệp qua `/me/business-application` và báo sai thông tin một địa điểm qua
`/places/{placeId}/reports`. Bài đăng có trạng thái duyệt:
`docs/contract/posts.md` mục 3 và 4.

Admin là người có `profiles.is_admin = true`. Cờ này chỉ đặt được bằng SQL, không endpoint nào đổi nó.
Endpoint `/admin/*` kiểm `is_admin` của người gọi rồi mới chạy truy vấn bằng vai trò của api, nên người dùng
không có quyền ghi nào trên `posts`, `profiles`, `user_reports` hay `travel_profiles` cho việc duyệt.
`/me/business-application` chạy dưới quyền của người gọi như `docs/contract/posts.md`. Bảng báo cáo địa điểm không
cấp quyền nào cho người dùng: api ghi bằng vai trò của mình, người báo luôn là người gọi.
Test: `apps/api/tests/admin_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Mọi thời điểm là chuỗi RFC 3339 theo UTC, có micro giây, kết thúc bằng `Z`
  (vd `2026-12-22T09:00:00.123456Z`).
- Mọi endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body (nếu có): `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số), tối đa 16 KiB
  (16384 byte), là một object. Trường lạ bị bỏ qua.
- Id trên đường dẫn là UUID dạng 36 ký tự có gạch nối, trừ `placeId` là `p` và 3 chữ số. Dạng khác là `404` của tài nguyên đó.
- Ghi chú (`note`, `detail`): chuỗi, bỏ khoảng trắng hai đầu, tối đa 500 ký tự, không chứa ký tự điều khiển
  nào ngoài xuống dòng (`\n`) và tab (`\t`). Thiếu, `null` hay rỗng sau khi bỏ khoảng trắng là không có ghi chú.
- `contact` của đơn doanh nghiệp chỉ người nộp và admin đọc được. api không ghi nó (hay tên, email) vào log.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                        | Status | Title                          | When                                                                                                    | Extra member                                                                                   |
| --------------------------- | ------ | ------------------------------ | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`              | 400    | Malformed JSON                 | body không phải JSON hợp lệ (kể cả body rỗng)                                                           |                                                                                                |
| `validation`                | 400    | Invalid request                | body hoặc query sai luật ở mục 4, 5                                                                     | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer vào body (`""` = cả body), hoặc `?<tên>` cho query |
| `unauthenticated`           | 401    | Authentication required        | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`          |                                                                                                |
| `not-admin`                 | 403    | Admin only                     | `/admin/*` khi người gọi không phải admin (kể cả khi chưa có dòng `profiles`)                            |                                                                                                |
| `post-not-found`            | 404    | Post not found                 | 5.3: không có bài quảng bá với id đó, hoặc id không phải UUID                                            |                                                                                                |
| `application-not-found`     | 404    | Business application not found | 5.5: không có đơn với id đó, hoặc id không phải UUID                                                     |                                                                                                |
| `report-not-found`          | 404    | Report not found               | 5.9, 5.12: không có báo cáo với id đó, hoặc id không phải UUID                                                 |                                                                                                |
| `place-not-found`           | 404    | Place not found                | 4.3: `placeId` trên đường dẫn sai dạng, hoặc không có địa điểm đó |  |
| `profile-not-found`         | 404    | Profile not found              | 4.2, 4.3: người gọi chưa có dòng `profiles`. 5.7, 5.10: không có tài khoản `{userId}`, hoặc id không phải UUID |                                                                                                |
| `method-not-allowed`        | 405    | Method not allowed             | method không có ở mục 3 cho đường dẫn đó. Kèm header `Allow`                                            |                                                                                                |
| `already-reviewed`          | 409    | Already reviewed               | duyệt bài, đơn hay báo cáo không còn ở trạng thái chờ (`pending` / `open`)                               |                                                                                                |
| `application-pending`       | 409    | Application already pending    | 4.2: người gọi đã có một đơn `pending`                                                                  |                                                                                                |
| `already-verified-business` | 409    | Already a verified business    | 4.2: người gọi đã là doanh nghiệp đã duyệt                                                              |                                                                                                |
| `body-too-large`            | 413    | Request body too large         | body lớn hơn 16 KiB                                                                                     |                                                                                                |
| `unsupported-media-type`    | 415    | Unsupported media type         | endpoint có body mà `Content-Type` thiếu hoặc không phải `application/json`                             |                                                                                                |
| `internal`                  | 500    | Internal error                 | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                          |                                                                                                |
| `database-unavailable`      | 503    | Database unavailable           | api chưa cấu hình database, hoặc không kết nối được                                                     |                                                                                                |

Thứ tự kiểm tra, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. Admin (chỉ `/admin/*`) → `403 not-admin`
3. `Content-Type` → `415 unsupported-media-type`
4. Kích thước → `413 body-too-large`
5. JSON → `400 invalid-json`; JSON không phải object → `400 validation` với `pointer` `""`
6. Các trường và query → `400 validation`; mọi chỗ sai được báo cùng lúc
7. Id trên đường dẫn đúng dạng, rồi sự tồn tại → `404` của tài nguyên đó
8. Trạng thái → `409`

Người không phải admin không bao giờ biết một id có tồn tại hay không: bước 2 đứng trước bước 7.

## 3. Đường dẫn

| Đường dẫn                                       | Việc                               | `Allow` của `405` |
| ----------------------------------------------- | ---------------------------------- | ----------------- |
| `/me/business-application`                      | xem, nộp đơn doanh nghiệp (4.1, 4.2) | `GET, HEAD, POST` |
| `/admin/overview`                               | số việc đang chờ (5.1)             | `GET, HEAD`       |
| `/admin/posts`                                  | bài quảng bá (5.2)                 | `GET, HEAD`       |
| `/admin/posts/{postId}/review`                  | duyệt bài (5.3)                    | `POST`            |
| `/admin/business-applications`                  | đơn doanh nghiệp (5.4)             | `GET, HEAD`       |
| `/admin/business-applications/{applicationId}/review` | duyệt đơn (5.5)              | `POST`            |
| `/admin/businesses`                             | doanh nghiệp hiện có (5.6)         | `GET, HEAD`       |
| `/admin/users/{userId}/business`                | cấp, thu hồi doanh nghiệp (5.7)    | `PUT`             |
| `/admin/users/{userId}/companion-visibility`    | ẩn, bỏ ẩn khỏi gợi ý và tìm kiếm (5.10)        | `PUT`             |
| `/admin/reports`                                | báo cáo người dùng (5.8)           | `GET, HEAD`       |
| `/admin/reports/{reportId}/review`              | xử lý báo cáo (5.9)                | `POST`            |
| `/places/{placeId}/reports`                     | báo sai thông tin địa điểm (4.3)   | `POST`            |
| `/admin/place-reports`                          | báo cáo địa điểm (5.11)            | `GET, HEAD`       |
| `/admin/place-reports/{reportId}/review`        | xử lý báo cáo địa điểm (5.12)      | `POST`            |

## 4. Người dùng

### 4.0 Tài nguyên

**Application**

```json
{
  "id": "5c2e…",
  "status": "pending",
  "businessName": "Cà phê Phố Cũ",
  "contact": "0901 234 567",
  "detail": "Quán cà phê ở quận 1",
  "placeId": "p012",
  "reviewNote": null,
  "reviewedAt": null,
  "createdAt": "2026-12-22T09:00:00.123456Z"
}
```

| Trường       | Luật                                                                              |
| ------------ | --------------------------------------------------------------------------------- |
| `status`     | `pending` (chờ duyệt), `approved` (đã duyệt), `rejected` (bị từ chối)             |
| `detail`     | `null` hoặc chuỗi 1–500 ký tự                                                     |
| `placeId`    | `null` hoặc id địa điểm (`p` và 3 chữ số) mà doanh nghiệp gắn với                 |
| `reviewNote` | ghi chú của admin khi duyệt hay từ chối, hoặc `null`. Luôn có khi `rejected`      |
| `reviewedAt` | lúc admin xử lý, `null` khi `pending`                                             |

### 4.1 `GET /me/business-application` — đơn mới nhất của người gọi

`200`: `{ "application": Application | null }`, đơn có `createdAt` mới nhất, `null` khi chưa nộp lần nào.

### 4.2 `POST /me/business-application` — nộp đơn

| Trường         | Luật                                                                                                   | `pointer` khi sai |
| -------------- | ------------------------------------------------------------------------------------------------------ | ----------------- |
| `businessName` | bắt buộc, chuỗi; bỏ khoảng trắng hai đầu dài 1–80 ký tự                                                | `/businessName`   |
| `contact`      | bắt buộc, chuỗi; bỏ khoảng trắng hai đầu dài 1–120 ký tự (số điện thoại, email hay trang web)          | `/contact`        |
| `detail`       | ghi chú (mục 1)                                                                                        | `/detail`         |
| `placeId`      | thiếu, `null`, hoặc id địa điểm có thật: `p` và 3 chữ số. Không có địa điểm đó cũng là `validation`    | `/placeId`        |

Các chuỗi lưu bản đã bỏ khoảng trắng. `201`: Application vừa tạo, `status` `pending`. Sau các bước của mục 2:
chưa có dòng `profiles` → `404 profile-not-found`; đã là doanh nghiệp → `409 already-verified-business`; đang có
đơn `pending` → `409 application-pending`. Đơn bị từ chối thì nộp đơn mới được.

### 4.3 `POST /places/{placeId}/reports` — báo sai thông tin địa điểm

Chỉ ghi nhận báo cáo để admin xem; không endpoint nào ở đây đổi dữ liệu địa điểm.

| Trường   | Luật                                                              | `pointer` khi sai |
| -------- | ----------------------------------------------------------------- | ----------------- |
| `reason` | bắt buộc, một trong các mã dưới đây                               | `/reason`         |
| `detail` | ghi chú (mục 1). **Bắt buộc** khi `reason` là `other`             | `/detail`         |

| `reason`            | Nghĩa                                       |
| ------------------- | ------------------------------------------- |
| `closed`            | không tồn tại hoặc đã đóng cửa hẳn          |
| `wrong_address`     | sai địa chỉ hoặc vị trí trên bản đồ         |
| `wrong_description` | ảnh hoặc mô tả không đúng                   |
| `wrong_price`       | sai giá                                     |
| `wrong_hours`       | sai giờ mở cửa                              |
| `wrong_route`       | sai đường đi hoặc thời gian di chuyển       |
| `other`             | lỗi khác                                    |

`201`: PlaceReport `{ "id", "placeId", "reason", "detail", "status": "open", "createdAt", "updatedAt" }`. Mỗi người
có nhiều nhất một báo cáo `open` cho cùng địa điểm và cùng `reason`: gửi lại thì báo cáo đó được cập nhật (`id`,
`createdAt` giữ nguyên, `updatedAt` mới; không kèm `detail` thì giữ ghi chú cũ). Báo cáo đã xử lý thì gửi lại tạo báo
cáo mới. Không có địa điểm → `404 place-not-found`; người gọi chưa có dòng `profiles` → `404 profile-not-found`.

## 5. Admin

Mọi endpoint ở đây: người gọi không phải admin → `403 not-admin` (mục 2 bước 2).

### 5.0 Tài nguyên

**AdminPost**: Post của `docs/contract/posts.md` mục 3 (`likedByMe` của admin, `reviewNote` luôn hiện), cộng thêm
`reviewedAt` (`null` khi `pending`) và `reviewedBy` (id admin đã xử lý, hoặc `null`).

**AdminApplication**: Application (mục 4.0) cộng `applicant`: Author của `posts.md` mục 3 (id, tên hiện tại,
ảnh, `isVerifiedBusiness` hiện tại).

**Business**: `{ "id": "6f1c…", "displayName": "Cà phê Phố Cũ", "avatarPath": null, "approvedAt": "…" | null }`.
`approvedAt` là `reviewedAt` của đơn `approved` gần nhất của người này, `null` khi họ chưa có đơn nào được duyệt
(được cấp bằng SQL hay qua 5.7).

**AdminReport**

```json
{
  "id": "8d4a…",
  "status": "open",
  "reason": "spam",
  "detail": "Gửi link quảng cáo",
  "reporter": Author,
  "reported": Author,
  "reportedHidden": false,
  "otherReportCount": 2,
  "createdAt": "2026-12-20T10:00:00.000000Z",
  "updatedAt": "2026-12-21T08:00:00.000000Z",
  "resolutionNote": null,
  "resolvedAt": null
}
```

| Trường             | Luật                                                                                                  |
| ------------------ | ----------------------------------------------------------------------------------------------------- |
| `status`           | `open` (chưa xử lý), `resolved` (đã xử lý), `dismissed` (bỏ qua)                                      |
| `reason`, `detail` | như Report của `docs/contract/companions.md` mục 3.5                                                  |
| `reportedHidden`   | người bị báo đang bị admin ẩn khỏi gợi ý và tìm kiếm bạn đồng hành                                                |
| `otherReportCount` | số báo cáo **khác** đang nhắm cùng người bị báo, mọi trạng thái                                       |
| `updatedAt`        | lần người báo báo cáo (hoặc báo cáo lại) gần nhất. Báo cáo lại một báo cáo đã xử lý đưa nó về `open` |

**AdminPlaceReport**

```json
{
  "id": "3e9b…",
  "status": "open",
  "reason": "wrong_price",
  "detail": "Vé giờ là 80.000đ",
  "place": { "id": "p012", "name": "Bảo tàng Mỹ thuật" },
  "reporter": Author,
  "createdAt": "2026-12-23T09:00:00.000000Z",
  "updatedAt": "2026-12-23T09:00:00.000000Z",
  "resolutionNote": null,
  "resolvedAt": null
}
```

`status` như AdminReport; `reason`, `detail` như 4.3.

### 5.1 `GET /admin/overview`

`200`: `{ "pendingPosts": int, "pendingApplications": int, "openReports": int, "openPlaceReports": int }`, mỗi số ≥ 0.
`openReports` là báo cáo người dùng (5.8), `openPlaceReports` là báo cáo địa điểm (5.11).

### 5.2 `GET /admin/posts` — bài quảng bá theo trạng thái

| Query    | Luật                                                                                  |
| -------- | ------------------------------------------------------------------------------------- |
| `status` | `pending` (mặc định), `approved`, `rejected`                                          |
| `before` | như `GET /posts`: chỉ trả bài có `createdAt` cũ hơn thời điểm này                     |
| `limit`  | số nguyên 1–50, mặc định 20                                                           |

Chỉ bài `promo` (bài `moment` không cần duyệt). `200`: `{ "posts": [AdminPost], "nextBefore": string | null }`,
bài mới trước, `nextBefore` như `GET /posts`. Giá trị sai luật → `400 validation` (`?status`, `?before`, `?limit`).

### 5.3 `POST /admin/posts/{postId}/review` — duyệt bài quảng bá

| Trường     | Luật                                                       | `pointer` khi sai |
| ---------- | ---------------------------------------------------------- | ----------------- |
| `decision` | bắt buộc; `"approve"` hoặc `"reject"`                      | `/decision`       |
| `note`     | ghi chú (mục 1). **Bắt buộc** khi `reject`                 | `/note`           |

`200`: AdminPost sau khi duyệt. `approve`: bài hiện ở bảng tin của mọi người. `reject`: bài chỉ tác giả thấy, kèm
`reviewNote`. Không có bài `promo` với id đó → `404 post-not-found`. Bài không còn `pending` →
`409 already-reviewed`, không đổi gì (quyết định không sửa lại được).

### 5.4 `GET /admin/business-applications`

Query `status`: `pending` (mặc định), `approved`, `rejected`. `200`: `{ "applications": [AdminApplication] }`, tối
đa 100 đơn: `pending` cũ trước (ai nộp trước được xem trước), hai trạng thái kia mới xử lý trước.

### 5.5 `POST /admin/business-applications/{applicationId}/review` — duyệt đơn

Body như 5.3. `200`: AdminApplication sau khi duyệt. `approve` đặt `isVerifiedBusiness` của người nộp thành
`true` **cùng một transaction** với đổi trạng thái đơn: không bao giờ có đơn `approved` mà người nộp chưa là
doanh nghiệp vì một lỗi giữa chừng. `reject` không đổi `isVerifiedBusiness`. Không có đơn → `404
application-not-found`; đơn không còn `pending` → `409 already-reviewed`.

### 5.6 `GET /admin/businesses` — doanh nghiệp hiện có

`200`: `{ "businesses": [Business] }`, các tài khoản có `isVerifiedBusiness`, theo tên rồi theo `id`, tối đa 200.

### 5.7 `PUT /admin/users/{userId}/business` — cấp hoặc thu hồi doanh nghiệp

Body `{ "isVerifiedBusiness": bool }` (bắt buộc, `pointer` `/isVerifiedBusiness`). `200`:
`{ "userId": "…", "isVerifiedBusiness": bool }`. Gửi lại cùng giá trị không đổi gì. Thu hồi không xoá hay ẩn bài
cũ; bài quảng bá còn `pending` vẫn chờ duyệt, và người đó không đăng bài quảng bá mới được nữa
(`posts.md` 4.2: `403 not-verified-business`). Không đổi `isAdmin`. Không có tài khoản → `404 profile-not-found`.

### 5.8 `GET /admin/reports`

Query `status`: `open` (mặc định), `resolved`, `dismissed`. `200`: `{ "reports": [AdminReport] }`, tối đa 100,
`updatedAt` mới trước. Báo cáo địa điểm ở 5.11.

### 5.9 `POST /admin/reports/{reportId}/review` — xử lý báo cáo

| Trường        | Luật                                                                                       | `pointer` khi sai |
| ------------- | ------------------------------------------------------------------------------------------ | ----------------- |
| `decision`    | bắt buộc; `"resolve"` hoặc `"dismiss"`                                                     | `/decision`       |
| `hideProfile` | thiếu (mặc định `false`) hoặc `true`/`false` JSON. `true` chỉ đi với `resolve`             | `/hideProfile`    |
| `note`        | ghi chú (mục 1), không bắt buộc                                                            | `/note`           |

`200`: AdminReport sau khi xử lý. `hideProfile: true` ẩn người bị báo khỏi **gợi ý và tìm kiếm bạn đồng hành** của mọi
người (`docs/contract/companions.md` 4.2, 4.6), kể cả khi họ tự bật lại công khai; họ vẫn xem được gợi ý của mình và
tìm được người khác, bài đăng và tin nhắn không đổi. Không có báo cáo → `404 report-not-found`; báo cáo không còn `open` → `409
already-reviewed`. Bỏ ẩn: 5.10.

### 5.10 `PUT /admin/users/{userId}/companion-visibility` — ẩn hoặc bỏ ẩn khỏi gợi ý và tìm kiếm

Body `{ "hidden": bool }` (bắt buộc, `pointer` `/hidden`). `200`: `{ "userId": "…", "hidden": bool }`. `hidden: true`
có tác dụng như `hideProfile` của 5.9; `false` cho người đó hiện lại trong gợi ý và tìm kiếm nếu họ đang công khai. Gửi lại cùng
giá trị không đổi gì, không đổi báo cáo nào. Không có tài khoản → `404 profile-not-found`.

### 5.11 `GET /admin/place-reports` — báo cáo địa điểm

Query `status` như 5.8. `200`: `{ "reports": [AdminPlaceReport] }`, tối đa 100, `updatedAt` mới trước.

### 5.12 `POST /admin/place-reports/{reportId}/review` — xử lý báo cáo địa điểm

| Trường     | Luật                                        | `pointer` khi sai |
| ---------- | ------------------------------------------- | ----------------- |
| `decision` | bắt buộc; `"resolve"` hoặc `"dismiss"`      | `/decision`       |
| `note`     | ghi chú (mục 1), không bắt buộc             | `/note`           |

`200`: AdminPlaceReport sau khi xử lý. Chỉ đổi trạng thái báo cáo: admin tự sửa dữ liệu địa điểm trong database.
Không có báo cáo → `404 report-not-found`; báo cáo không còn `open` → `409 already-reviewed`.

## 6. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, giá trị trạng thái hay `type` lỗi. Client bỏ qua trường lạ và
xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 22 Dec 2026 | Bản đầu. |
| 22 Dec 2026 | 5.6: tối đa 200, `approvedAt` theo đơn được duyệt gần nhất. Thêm 5.10 (bỏ ẩn khỏi gợi ý). |
| 23 Dec 2026 | Thêm báo sai thông tin địa điểm: 4.3, 5.11, 5.12, `place-not-found`, `openPlaceReports` ở 5.1. |
| 23 Dec 2026 | 5.9, 5.10: ẩn khỏi gợi ý **và tìm kiếm** bạn đồng hành (`companions.md` 4.6). |
