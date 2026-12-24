# Quản trị (`/admin/*`, `/me/business-application`, `/places/{placeId}/reports`) — contract, version 1

Admin duyệt bài quảng bá, duyệt đơn xin làm tài khoản doanh nghiệp và xử lý báo cáo người dùng (F9). Người
dùng xin làm doanh nghiệp qua `/me/business-application` và báo sai thông tin một địa điểm qua
`/places/{placeId}/reports`. Bài đăng có trạng thái duyệt:
`docs/contract/posts.md` mục 3 và 4.

Admin là người có `profiles.is_admin = true`. Cờ này chỉ đặt được bằng SQL, không endpoint nào đổi nó.
Observer là người có `profiles.is_observer = true`, cũng chỉ đặt được bằng SQL: quyền **chỉ đọc** cả khu quản trị.
Observer gọi được mọi endpoint `GET` (và `HEAD`) dưới `/admin/*`: 5.1, 5.2, 5.4, 5.6, 5.8, 5.11 và 5.13–5.18, thấy
đúng dữ liệu admin thấy. Mọi endpoint `/admin/*` ghi (`POST`, `PUT`, `PATCH`, `DELETE`: 5.3, 5.5, 5.7, 5.9, 5.10,
5.12) vẫn chỉ admin gọi được; observer gọi chúng nhận `403 not-admin` như người thường, và không có gì đổi. Admin gọi
được mọi endpoint, có hay không có `is_observer`.
Endpoint `/admin/*` kiểm `is_admin` (hay, với endpoint đọc, `is_admin or is_observer`) của người gọi rồi mới chạy
truy vấn bằng vai trò của api, nên người dùng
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
- `contact` của đơn doanh nghiệp chỉ người nộp, admin và observer đọc được. api không ghi nó (hay tên, email) vào log.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                        | Status | Title                          | When                                                                                                    | Extra member                                                                                   |
| --------------------------- | ------ | ------------------------------ | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`              | 400    | Malformed JSON                 | body không phải JSON hợp lệ (kể cả body rỗng)                                                           |                                                                                                |
| `validation`                | 400    | Invalid request                | body hoặc query sai luật ở mục 4, 5                                                                     | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer vào body (`""` = cả body), hoặc `?<tên>` cho query |
| `unauthenticated`           | 401    | Authentication required        | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`          |                                                                                                |
| `not-admin`                 | 403    | Admin only                     | `/admin/*` ghi (5.3, 5.5, 5.7, 5.9, 5.10, 5.12) khi người gọi không phải admin (kể cả khi chưa có dòng `profiles`); `GET /admin/*` khi người gọi không phải admin cũng không phải observer |                                                                                                |
| `post-not-found`            | 404    | Post not found                 | 5.3: không có bài quảng bá với id đó, hoặc id không phải UUID                                            |                                                                                                |
| `application-not-found`     | 404    | Business application not found | 5.5: không có đơn với id đó, hoặc id không phải UUID                                                     |                                                                                                |
| `report-not-found`          | 404    | Report not found               | 5.9, 5.12: không có báo cáo với id đó, hoặc id không phải UUID                                                 |                                                                                                |
| `place-not-found`           | 404    | Place not found                | 4.3: `placeId` trên đường dẫn sai dạng, hoặc không có địa điểm đó |  |
| `conversation-not-found`    | 404    | Conversation not found         | 5.14: không có cuộc chat Agent với id đó, hoặc id không phải UUID                                        |                                                                                                |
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
2. Admin (chỉ `/admin/*`; endpoint `GET` nhận cả observer) → `403 not-admin`
3. `Content-Type` → `415 unsupported-media-type`
4. Kích thước → `413 body-too-large`
5. JSON → `400 invalid-json`; JSON không phải object → `400 validation` với `pointer` `""`
6. Các trường và query → `400 validation`; mọi chỗ sai được báo cùng lúc
7. Id trên đường dẫn đúng dạng, rồi sự tồn tại → `404` của tài nguyên đó
8. Trạng thái → `409`

Người không phải admin (hay observer, với endpoint `GET`) không bao giờ biết một id có tồn tại hay không: bước 2 đứng
trước bước 7.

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
| `/admin/agent-conversations`                    | cuộc chat Agent của mọi người (5.13) | `GET, HEAD`     |
| `/admin/agent-conversations/{conversationId}`   | một cuộc chat và trace (5.14)      | `GET, HEAD`       |
| `/admin/agent-metrics`                          | chỉ số các lượt Agent (5.15)       | `GET, HEAD`       |
| `/admin/alerts`                                 | lịch sử alert của SLO (5.16)       | `GET, HEAD`       |
| `/admin/plan-sessions`                          | phiên lập lịch và thời gian (5.17) | `GET, HEAD`       |
| `/admin/logs`                                   | dòng log của api theo id (5.18)    | `GET, HEAD`       |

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

| Trường        | Luật                                                              | `pointer` khi sai |
| ------------- | ----------------------------------------------------------------- | ----------------- |
| `reason`      | bắt buộc, một trong các mã dưới đây                               | `/reason`         |
| `detail`      | ghi chú (mục 1). **Bắt buộc** khi `reason` là `other`             | `/detail`         |
| `itineraryId` | thiếu, `null`, hoặc UUID 36 ký tự: lịch trình (`docs/contract/itineraries.md`) mà người gọi đang xem khi báo điểm này | `/itineraryId` |

| `reason`            | Nghĩa                                       |
| ------------------- | ------------------------------------------- |
| `closed`            | không tồn tại hoặc đã đóng cửa hẳn          |
| `wrong_address`     | sai địa chỉ hoặc vị trí trên bản đồ         |
| `wrong_description` | ảnh hoặc mô tả không đúng                   |
| `wrong_price`       | sai giá                                     |
| `wrong_hours`       | sai giờ mở cửa                              |
| `wrong_route`       | sai đường đi hoặc thời gian di chuyển       |
| `too_far`           | quá xa so với các điểm khác của lịch        |
| `not_a_good_fit`    | không hợp với chuyến đi                     |
| `other`             | lỗi khác                                    |

`201`: PlaceReport `{ "id", "placeId", "reason", "detail", "status": "open", "createdAt", "updatedAt" }`. Mỗi người
có nhiều nhất một báo cáo `open` cho cùng địa điểm và cùng `reason`: gửi lại thì báo cáo đó được cập nhật (`id`,
`createdAt` giữ nguyên, `updatedAt` mới; không kèm `detail` thì giữ ghi chú cũ). Báo cáo đã xử lý thì gửi lại tạo báo
cáo mới. Không có địa điểm → `404 place-not-found`; người gọi chưa có dòng `profiles` → `404 profile-not-found`.

**Báo từ một lịch.** Có `itineraryId` thì, sau khi `placeId` trên đường dẫn đúng dạng (bước 7) và trước khi tìm địa
điểm, server kiểm: người gọi đọc được lịch đó (`docs/contract/itineraries.md` 4.4: người đã lưu hoặc thành viên của
nhóm của lịch) **và** `placeId` là một điểm dừng của lịch; không thì `400 validation` (`pointer` `/itineraryId`), không
có gì được lưu. Báo cáo được lưu với `itineraryId` và `conversationId` **của lịch** (cuộc chat Agent đã dựng lịch, hoặc
`null`), không bao giờ một id cuộc chat client gửi. Báo lại một báo cáo đang `open` không kèm `itineraryId` giữ liên
kết cũ. Server ghi một dòng log JSON `place report filed` với `report_id`, `place_id`, `reason`, `itinerary_id`,
`conversation_id` (không tên, email hay `detail`), nên báo cáo hiện trong nhật ký của lượt Agent đã dựng lịch
(`conversationId`, 5.14).

## 5. Admin

Endpoint `GET` ở đây (5.1, 5.2, 5.4, 5.6, 5.8, 5.11, 5.13–5.18): admin hoặc observer; người khác → `403 not-admin`
(mục 2 bước 2). Endpoint ghi (5.3, 5.5, 5.7, 5.9, 5.10, 5.12): chỉ admin; observer hay người khác → `403 not-admin`,
không đổi gì.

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
  "itineraryId": "0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b",
  "conversationId": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "createdAt": "2026-12-23T09:00:00.000000Z",
  "updatedAt": "2026-12-23T09:00:00.000000Z",
  "resolutionNote": null,
  "resolvedAt": null
}
```

`status` như AdminReport; `reason`, `detail` như 4.3. `itineraryId` là lịch mà người báo đã báo từ đó, `null` khi báo
từ trang địa điểm hoặc khi lịch đã bị xoá; `conversationId` là cuộc chat Agent của lịch đó (5.14), `null` khi không có.

### 5.1 `GET /admin/overview`

Quyền: admin hoặc observer.

`200`: `{ "pendingPosts": int, "pendingApplications": int, "openReports": int, "openPlaceReports": int }`, mỗi số ≥ 0.
`openReports` là báo cáo người dùng (5.8), `openPlaceReports` là báo cáo địa điểm (5.11).

### 5.2 `GET /admin/posts` — bài quảng bá theo trạng thái

Quyền: admin hoặc observer.

| Query    | Luật                                                                                  |
| -------- | ------------------------------------------------------------------------------------- |
| `status` | `pending` (mặc định), `approved`, `rejected`                                          |
| `before` | như `GET /posts`: chỉ trả bài có `createdAt` cũ hơn thời điểm này                     |
| `limit`  | số nguyên 1–50, mặc định 20                                                           |

Chỉ bài `promo` (bài `moment` không cần duyệt). `200`: `{ "posts": [AdminPost], "nextBefore": string | null }`,
bài mới trước, `nextBefore` như `GET /posts`. Giá trị sai luật → `400 validation` (`?status`, `?before`, `?limit`).

### 5.3 `POST /admin/posts/{postId}/review` — duyệt bài quảng bá

Quyền: chỉ admin; observer → `403 not-admin`.

| Trường     | Luật                                                       | `pointer` khi sai |
| ---------- | ---------------------------------------------------------- | ----------------- |
| `decision` | bắt buộc; `"approve"` hoặc `"reject"`                      | `/decision`       |
| `note`     | ghi chú (mục 1). **Bắt buộc** khi `reject`                 | `/note`           |

`200`: AdminPost sau khi duyệt. `approve`: bài hiện ở bảng tin của mọi người. `reject`: bài chỉ tác giả thấy, kèm
`reviewNote`. Không có bài `promo` với id đó → `404 post-not-found`. Bài không còn `pending` →
`409 already-reviewed`, không đổi gì (quyết định không sửa lại được).

### 5.4 `GET /admin/business-applications`

Quyền: admin hoặc observer.

Query `status`: `pending` (mặc định), `approved`, `rejected`. `200`: `{ "applications": [AdminApplication] }`, tối
đa 100 đơn: `pending` cũ trước (ai nộp trước được xem trước), hai trạng thái kia mới xử lý trước.

### 5.5 `POST /admin/business-applications/{applicationId}/review` — duyệt đơn

Quyền: chỉ admin; observer → `403 not-admin`.

Body như 5.3. `200`: AdminApplication sau khi duyệt. `approve` đặt `isVerifiedBusiness` của người nộp thành
`true` **cùng một transaction** với đổi trạng thái đơn: không bao giờ có đơn `approved` mà người nộp chưa là
doanh nghiệp vì một lỗi giữa chừng. `reject` không đổi `isVerifiedBusiness`. Không có đơn → `404
application-not-found`; đơn không còn `pending` → `409 already-reviewed`.

### 5.6 `GET /admin/businesses` — doanh nghiệp hiện có

Quyền: admin hoặc observer.

`200`: `{ "businesses": [Business] }`, các tài khoản có `isVerifiedBusiness`, theo tên rồi theo `id`, tối đa 200.

### 5.7 `PUT /admin/users/{userId}/business` — cấp hoặc thu hồi doanh nghiệp

Quyền: chỉ admin; observer → `403 not-admin`.

Body `{ "isVerifiedBusiness": bool }` (bắt buộc, `pointer` `/isVerifiedBusiness`). `200`:
`{ "userId": "…", "isVerifiedBusiness": bool }`. Gửi lại cùng giá trị không đổi gì. Thu hồi không xoá hay ẩn bài
cũ; bài quảng bá còn `pending` vẫn chờ duyệt, và người đó không đăng bài quảng bá mới được nữa
(`posts.md` 4.2: `403 not-verified-business`). Không đổi `isAdmin`. Không có tài khoản → `404 profile-not-found`.

### 5.8 `GET /admin/reports`

Quyền: admin hoặc observer.

Query `status`: `open` (mặc định), `resolved`, `dismissed`. `200`: `{ "reports": [AdminReport] }`, tối đa 100,
`updatedAt` mới trước. Báo cáo địa điểm ở 5.11.

### 5.9 `POST /admin/reports/{reportId}/review` — xử lý báo cáo

Quyền: chỉ admin; observer → `403 not-admin`.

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

Quyền: chỉ admin; observer → `403 not-admin`.

Body `{ "hidden": bool }` (bắt buộc, `pointer` `/hidden`). `200`: `{ "userId": "…", "hidden": bool }`. `hidden: true`
có tác dụng như `hideProfile` của 5.9; `false` cho người đó hiện lại trong gợi ý và tìm kiếm nếu họ đang công khai. Gửi lại cùng
giá trị không đổi gì, không đổi báo cáo nào. Không có tài khoản → `404 profile-not-found`.

### 5.11 `GET /admin/place-reports` — báo cáo địa điểm

Quyền: admin hoặc observer.

| Query            | Luật                                                                                                     |
| ---------------- | -------------------------------------------------------------------------------------------------------- |
| `status`         | như 5.8. Thiếu: `open`, trừ khi có `conversationId` thì mọi trạng thái                                     |
| `conversationId` | không bắt buộc. UUID dạng 36 ký tự có gạch: chỉ báo cáo có `conversationId` này (báo cáo từ lịch Agent đã dựng trong cuộc chat đó, 4.3) |

Giá trị sai luật → `400 validation` (`?status`, `?conversationId`). `200`: `{ "reports": [AdminPlaceReport] }`, tối đa
100, `updatedAt` mới trước. Trang của một cuộc chat (5.14) đọc báo cáo của nó bằng `?conversationId=`.

### 5.12 `POST /admin/place-reports/{reportId}/review` — xử lý báo cáo địa điểm

Quyền: chỉ admin; observer → `403 not-admin`.

| Trường     | Luật                                        | `pointer` khi sai |
| ---------- | ------------------------------------------- | ----------------- |
| `decision` | bắt buộc; `"resolve"` hoặc `"dismiss"`      | `/decision`       |
| `note`     | ghi chú (mục 1), không bắt buộc             | `/note`           |

`200`: AdminPlaceReport sau khi xử lý. Chỉ đổi trạng thái báo cáo: admin tự sửa dữ liệu địa điểm trong database.
Không có báo cáo → `404 report-not-found`; báo cáo không còn `open` → `409 already-reviewed`.

### 5.13 `GET /admin/agent-conversations` — cuộc chat Agent của mọi người

Nhật ký các lần chạy Agent (`docs/contract/agent.md` 4.10) để admin tra lại một lượt. Admin và observer đọc được
chữ người dùng đã gõ cho Agent. Quyền: admin hoặc observer; bước 2 (`403 not-admin`) đứng trước mọi kiểm tra query.

| Query   | Luật                                                                                                      |
| ------- | --------------------------------------------------------------------------------------------------------- |
| `limit` | số nguyên 1–100, mặc định 50                                                                              |
| `id`    | không bắt buộc. UUID dạng 36 ký tự có gạch: id của một cuộc chat **hoặc** `runId` của một lượt (5.14). Có thì chỉ trả cuộc khớp (0 hoặc 1 phần tử) |

Giá trị sai luật → `400 validation` (`?limit`, `?id`). `200`: `{ "conversations": [AgentConversationSummary] }`,
`updatedAt` mới trước, rồi theo `id`.

```json
{
  "id": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "title": "Mai đi bảo tàng",
  "userId": "6f1c2a9e-1b0d-4c8e-9f3a-2d7b5e4c1a00",
  "ownerName": "Đạt",
  "createdAt": "2026-12-23T03:15:00.123456Z",
  "updatedAt": "2026-12-23T03:16:10.456789Z",
  "messageCount": 4,
  "runCount": 2,
  "lastOutcome": "complete"
}
```

| Trường         | Luật                                                                                     |
| -------------- | ---------------------------------------------------------------------------------------- |
| `ownerName`    | `displayName` hiện tại của chủ cuộc, `null` khi chưa có                                  |
| `messageCount` | số tin của cuộc (mọi `kind`), ≥ 0                                                        |
| `runCount`     | số lượt đã ghi trace (agent.md 4.10), ≥ 0. Lượt chạy trước khi có trace không được đếm   |
| `lastOutcome`  | `outcome` của lượt mới nhất, `null` khi chưa có lượt nào. Chuỗi mở (có thể thêm giá trị) |

### 5.14 `GET /admin/agent-conversations/{conversationId}` — một cuộc chat và trace

Quyền: admin hoặc observer.

`200`: AgentConversationSummary (5.13) không có `messageCount`, `runCount`, `lastOutcome`, cộng:

- `messages`: các tin của cuộc theo thứ tự gửi, tối đa 500, mỗi tin
  `{ "id", "role", "kind", "text", "payload", "contextTokens", "createdAt" }` như tin của agent.md 4.7 (`id` là
  `messageId` của 4.1/4.2; `payload` `null` với `kind` `text`; `contextTokens` số hoặc `null`).
- `runs`: các lượt đã ghi trace (agent.md 4.10) theo `startedAt` cũ trước, tối đa 200, mỗi lượt là AgentRun:

```json
{
  "runId": "0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650",
  "turn": "schedule",
  "messageId": 1043,
  "startedAt": "2026-12-23T03:16:01.000000Z",
  "elapsedMs": 9120,
  "outcome": "complete",
  "model": "gemini-3.5-flash-lite",
  "toolCalls": 5,
  "modelCalls": 3,
  "repairRounds": 1,
  "promptTokens": 18240,
  "completionTokens": 1310,
  "steps": [
    { "seq": 0, "kind": "tool", "name": "get_menu", "startMs": 2, "durationMs": 1, "ok": true, "detail": { "seeded": true } },
    { "seq": 1, "kind": "model", "name": "model call", "startMs": 3, "durationMs": 2810, "ok": true, "detail": { "outcome": "text", "promptTokens": 6020, "completionTokens": 410 } },
    { "seq": 2, "kind": "validator", "name": "validate", "startMs": 2815, "durationMs": 0, "ok": false, "detail": { "violations": ["outside-opening-hours"] } },
    { "seq": 3, "kind": "repair", "name": "repair round 1", "startMs": 2815, "durationMs": 0, "ok": true, "detail": { "rules": ["outside-opening-hours"] } }
  ]
}
```

| Trường                                        | Luật                                                                                         |
| --------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `turn`                                        | `suggest` (4.1) hoặc `schedule` (4.2)                                                        |
| `messageId`                                   | id tin Agent kết thúc lượt; `null` khi tin đó không lưu được                                 |
| `elapsedMs`, `toolCalls`, `modelCalls`, `repairRounds`, `promptTokens`, `completionTokens` | số nguyên ≥ 0                |
| `outcome`                                     | chuỗi mở: `complete`, `draft`, `question`, `candidates`, `timeout`, `agent-unavailable`, `agent-failed`, `store-error`, … |
| `model`                                       | tên model của gateway lúc lượt chạy, `null` khi không cấu hình                               |
| `steps`                                       | theo `seq` tăng dần. Mỗi bước: `kind` (chuỗi mở: `model`, `tool`, `repair`, `validator`), `name`, `startMs` (ms từ đầu lượt), `durationMs` (≥ 0), `ok`, `detail` (object, trường theo `kind`, agent.md 4.10) |
| `planSeq`                                     | kế hoạch thứ mấy của cuộc (agent.md 4.4), từ 0; `null` với lượt ghi trước 23 Dec 2026         |
| `limitHit`                                    | giới hạn đã dừng lượt (agent.md 4.10), chuỗi mở hoặc `null`                                  |
| `logs`                                        | các dòng log của lượt (agent.md 4.10), theo thứ tự ghi: `{ "time", "level", "target", "message", "fields" }`, tối đa 200 |

Không có cuộc với id đó, hoặc id không phải UUID → `404 conversation-not-found`.

### 5.15 `GET /admin/agent-metrics` — chỉ số các lượt Agent

Dashboard của nhật ký Agent, tính từ các lượt đã ghi (agent.md 4.10) có `startedAt` trong cửa sổ. Quyền: admin hoặc
observer; bước 2 đứng trước kiểm tra query.

| Query   | Luật                                  |
| ------- | ------------------------------------- |
| `hours` | số nguyên 1–168, mặc định 24 (cửa sổ) |

Sai luật → `400 validation` (`?hours`). `200`:

```json
{
  "from": "2026-12-22T09:00:00.000000Z",
  "to": "2026-12-23T09:00:00.000000Z",
  "hours": 24,
  "turns": 42,
  "plans": 11,
  "plansPerHour": [{ "hour": "2026-12-23T08:00:00.000000Z", "plans": 3 }],
  "planSeconds": { "p50": 14.2, "p90": 31.7 },
  "turnSeconds": { "p50": 5.1, "p90": 12.9 },
  "toolCalls": { "total": 180, "wellFormed": 176 },
  "repairRounds": { "total": 6, "runsWithRepairs": 4 },
  "violationsBlocked": { "total": 7, "byRule": [{ "rule": "outside-opening-hours", "count": 4 }] },
  "limitStops": { "toolCalls": 1, "deadline": 0, "repairs": 1, "planSpent": 0, "serverSchedule": 0 },
  "outcomes": [{ "outcome": "complete", "count": 9 }],
  "tokens": { "prompt": 402113, "completion": 30551 },
  "spend": { "windowMicroUsd": 196971, "monthMicroUsd": 512004, "capMicroUsd": 5000000 },
  "slo": {
    "turnSeconds": 60,
    "targetPercent": 90,
    "windowMinutes": 60,
    "minTurns": 5,
    "turnsInWindow": 7,
    "withinPercent": 100,
    "breached": false
  }
}
```

| Trường              | Luật                                                                                                                       |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `plans`             | số kế hoạch (cuộc, `planSeq`) có một lượt `schedule` trong cửa sổ. Lượt có `planSeq` `null` không tính                     |
| `plansPerHour`      | theo giờ UTC của lượt `schedule` đầu tiên của kế hoạch, giờ cũ trước; giờ không có kế hoạch nào không có phần tử           |
| `planSeconds`       | tổng `elapsedMs` các lượt của một kế hoạch (thời gian Agent chạy, không tính lúc người dùng chọn điểm), p50/p90; `null` khi chưa có kế hoạch |
| `turnSeconds`       | `elapsedMs` của từng lượt, p50/p90; `null` khi không có lượt nào                                                           |
| `toolCalls`         | số bước `tool` và số bước `tool` có `ok` `true` (cấu trúc đúng)                                                            |
| `violationsBlocked` | các mã luật ở bước `repair` (bản lịch bị gửi lại), đếm theo mã, nhiều trước                                                 |
| `limitStops`        | số lượt theo `limitHit`                                                                                                    |
| `outcomes`          | số lượt theo `outcome`, nhiều trước. Lỗi model là `agent-unavailable`, `agent-failed`; quá giờ là `timeout`                |
| `spend`             | micro-USD (số nguyên): token × giá mỗi 1M token của cấu hình api (agent.md 4.11). `monthMicroUsd` từ đầu tháng UTC         |
| `slo`               | SLO của agent.md 4.11 trên cửa sổ của nó tính tới `to`. `withinPercent` `null` khi ít hơn `minTurns` lượt; `breached` khi không `null` và nhỏ hơn `targetPercent` |

Số đếm, token và micro-USD là số nguyên ≥ 0; giây và phần trăm là số ≥ 0.

### 5.16 `GET /admin/alerts` — lịch sử alert

Quyền: admin hoặc observer.

`200`: `{ "alerts": [Alert] }`, `firedAt` mới trước, tối đa 100.

```json
{
  "id": "1b9d6bcd-bbfd-4b2d-9b5d-ab8dfbbd4bed",
  "rule": "turn-latency",
  "firedAt": "2026-12-23T08:15:02.123456Z",
  "resolvedAt": null,
  "valuePercent": 60,
  "targetPercent": 90,
  "turnSeconds": 60,
  "windowMinutes": 60,
  "turnsInWindow": 5,
  "runId": "0c7e5a1d-8f2b-4e6a-b3c9-71d4e2f8a650",
  "notified": true
}
```

`rule` là chuỗi mở. `runId` là lượt làm alert bắn. `notified`: webhook đã nhận (2xx). Một `rule` có tối đa một
alert đang mở (`resolvedAt` `null`).

### 5.17 `GET /admin/plan-sessions` — phiên lập lịch và thời gian

Các phiên lập lịch (`docs/contract/itineraries.md` 4.8) **mở** trong cửa sổ, để đọc thời gian từ lúc mở yêu cầu tới
lúc bấm Lưu của từng lần lập lịch, theo cách lập. Quyền: admin hoặc observer; bước 2 đứng trước kiểm tra query.

| Query   | Luật                                  |
| ------- | ------------------------------------- |
| `hours` | số nguyên 1–168, mặc định 24 (cửa sổ) |

Sai luật → `400 validation` (`?hours`). `200`:

```json
{
  "from": "2026-12-22T09:00:00.000000Z",
  "to": "2026-12-23T09:00:00.000000Z",
  "hours": 24,
  "sessions": [
    {
      "id": "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d",
      "userId": "6f1c2a9e-1b0d-4c8e-9f3a-2d7b5e4c1a00",
      "userName": "Đạt",
      "mode": "agent",
      "openedAt": "2026-12-23T08:00:00.123000Z",
      "savedAt": "2026-12-23T08:03:12.456000Z",
      "elapsedMs": 192333,
      "edits": 2,
      "checksWithViolations": 0,
      "violationsSeen": 0,
      "rejectedSaves": 0,
      "violationsBlocked": 0,
      "agentViolationsBlocked": 1,
      "itineraryId": "0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b",
      "conversationId": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77"
    }
  ],
  "medianSeconds": { "agent": 192.333, "manual": 410.2 },
  "agentToManual": 0.47
}
```

| Trường                   | Luật                                                                                                         |
| ------------------------ | ------------------------------------------------------------------------------------------------------------ |
| `sessions`               | `openedAt` mới trước, tối đa 500                                                                              |
| `userName`               | `displayName` hiện tại của người mở phiên, `null` khi chưa có                                                 |
| `mode`                   | `agent`, `manual` hoặc `null` (chưa lưu và chưa chọn cách lập). Chuỗi mở                                      |
| `savedAt`, `elapsedMs`   | lúc lưu và số mili giây từ `openedAt` tới đó; `null` khi phiên chưa lưu                                       |
| `edits`                  | số lần người dùng sửa bản nháp trước khi lưu (web đếm, itineraries.md 3.2 `session`); `null` khi chưa lưu      |
| `checksWithViolations`, `violationsSeen` | số lần `POST /itineraries/check` có vi phạm, và tổng số vi phạm của các lần đó               |
| `rejectedSaves`, `violationsBlocked` | số lần lưu bị `422 plan-rejected`, và tổng số vi phạm đã chặn các lần đó                         |
| `agentViolationsBlocked` | phiên `agent` đã lưu: số mã luật ở các bước `repair` (agent.md 4.10) của các lượt trong cuộc chat của lịch, bắt đầu từ `openedAt`; `0` với `manual` |
| `itineraryId`, `conversationId` | lịch đã lưu và cuộc chat Agent của nó; `null` khi chưa lưu hay không có                               |
| `medianSeconds`          | trung vị `elapsedMs` (giây) của các phiên **đã lưu** trong cửa sổ, theo `mode`; `null` khi không có phiên nào |
| `agentToManual`          | `medianSeconds.agent` chia `medianSeconds.manual`; `null` khi thiếu một trong hai                            |

Số đếm và mili giây là số nguyên ≥ 0; giây và tỉ số là số ≥ 0. Phiên không chứa tên, email hay chữ người dùng gõ,
ngoài `userName` đọc lúc trả lời.

### 5.18 `GET /admin/logs` — dòng log của api theo một id

Mọi dòng log JSON của api mức `INFO` trở lên (`docs/contract/agent.md` 4.10 "Định dạng log của api"), trong lượt Agent
hay ngoài lượt, cũng được lưu ở bảng `api_logs` 14 ngày, kèm các UUID dòng đó nhắc tới: `run_id`, `conversation_id`
của span `agent_turn`, và mọi UUID dạng 36 ký tự có gạch nằm trong `message` hay trong một giá trị của `fields`. Dòng
lưu là dòng stdout, mỗi `message` và mỗi giá trị của `fields` tối đa 2 KiB (cắt bớt): không tên, email hay chữ người
dùng gõ. Dòng của chính bộ ghi `api_logs` và của `sqlx` không được lưu. Ghi không bao giờ chặn hay làm lỗi một
request: khi hàng đợi đầy (10 000 dòng) dòng chỉ còn ở stdout. Không cấu hình database thì không lưu gì. Chỉ api đọc
và ghi bảng này (RLS bật, không policy nào). Quyền: admin hoặc observer; bước 2 đứng trước kiểm tra query.

| Query   | Luật                                                                                                                       |
| ------- | -------------------------------------------------------------------------------------------------------------------------- |
| `id`    | không bắt buộc. UUID dạng 36 ký tự có gạch: chỉ các dòng nhắc tới id này (lượt, cuộc chat, phiên lập lịch, lịch, alert, báo cáo, …) |
| `level` | không bắt buộc. `WARN` (dòng `WARN` và `ERROR`) hoặc `ERROR`                                                               |
| `hours` | số nguyên 1–168, mặc định 168 (cửa sổ)                                                                                     |

Sai luật → `400 validation` (`?id`, `?level`, `?hours`). `200`: các dòng có `time` trong cửa sổ, `time` mới trước;
tối đa 500 dòng khi có `id`, 200 dòng khi không có.

```json
{
  "from": "2026-12-17T09:00:00.000000Z",
  "to": "2026-12-24T09:00:00.000000Z",
  "hours": 168,
  "id": "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d",
  "level": null,
  "lines": [
    {
      "time": "2026-12-23T08:03:12.456789Z",
      "level": "INFO",
      "target": "atp_api::routes::sessions",
      "message": "plan session saved",
      "fields": { "session_id": "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d", "mode": "agent", "elapsed_ms": 192333 },
      "runId": null,
      "conversationId": null,
      "turn": null,
      "ids": ["9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d"]
    }
  ]
}
```

| Trường                            | Luật                                                                                  |
| --------------------------------- | ------------------------------------------------------------------------------------- |
| `id`, `level`                     | query đã dùng, `null` khi không có                                                    |
| `time`                            | lúc ghi dòng                                                                          |
| `level` của dòng                  | `INFO`, `WARN`, `ERROR` (chuỗi mở)                                                    |
| `fields`                          | object như dòng stdout                                                                |
| `runId`, `conversationId`, `turn` | của span `agent_turn` (agent.md 4.10), `null` khi dòng nằm ngoài lượt                 |
| `ids`                             | các UUID của dòng (chữ thường), không trùng                                           |

## 6. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, giá trị trạng thái hay `type` lỗi. Client bỏ qua trường lạ và
xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 22 Dec 2026 | Bản đầu. |
| 22 Dec 2026 | 5.6: tối đa 200, `approvedAt` theo đơn được duyệt gần nhất. Thêm 5.10 (bỏ ẩn khỏi gợi ý). |
| 23 Dec 2026 | Thêm báo sai thông tin địa điểm: 4.3, 5.11, 5.12, `place-not-found`, `openPlaceReports` ở 5.1. |
| 23 Dec 2026 | 5.9, 5.10: ẩn khỏi gợi ý **và tìm kiếm** bạn đồng hành (`companions.md` 4.6). |
| 23 Dec 2026 | Thêm 5.13, 5.14 (đánh số sau 5.11, 5.12 của báo cáo địa điểm) (nhật ký Agent: cuộc chat của mọi người và trace từng lượt), lỗi `conversation-not-found`. |
| 23 Dec 2026 | 5.14: AgentRun thêm `planSeq`, `limitHit`, `logs`. Thêm 5.15 (chỉ số), 5.16 (lịch sử alert). |
| 23 Dec 2026 | 4.3: `itineraryId` trong body (báo từ một lịch; báo cáo lưu `itineraryId`, `conversationId` của lịch, dòng log `place report filed`), lý do `too_far`, `not_a_good_fit`. AdminPlaceReport thêm `itineraryId`, `conversationId`. 5.11 thêm `?conversationId=`. Thêm 5.17 (phiên lập lịch). Không breaking: trường, giá trị và query mới. |
| 24 Dec 2026 | Thêm 5.18 (`GET /admin/logs`): mọi dòng log của api lưu 14 ngày ở `api_logs`, tìm theo một id. Không breaking: endpoint mới, không problem type mới. |
| 24 Dec 2026 | Observer (`profiles.is_observer`, chỉ đặt bằng SQL): gọi được 5.13–5.18 (chỉ đọc), mọi endpoint admin khác vẫn `403 not-admin`. Thứ tự kiểm tra của mục 2 giữ nguyên. Không breaking: không problem type mới, admin không đổi gì. |
| 24 Dec 2026 | Observer đọc được **mọi** endpoint `GET /admin/*` (thêm 5.1, 5.2, 5.4, 5.6, 5.8, 5.11; `contact` của đơn doanh nghiệp cũng hiện cho observer). Mọi endpoint ghi (5.3, 5.5, 5.7, 5.9, 5.10, 5.12) vẫn chỉ admin, observer nhận `403 not-admin`. Thứ tự kiểm tra của mục 2 giữ nguyên. Không breaking: không problem type mới, admin không đổi gì. |
