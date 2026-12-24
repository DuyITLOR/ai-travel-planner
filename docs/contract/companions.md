# Tìm bạn đồng hành (`/me/companion`, `/companions/suggestions`, `/companions/search`, `/me/blocks`, `/me/reports`) — contract, version 1

Tìm bạn đồng hành (F8): người dùng **bật hồ sơ công khai**, xem danh sách người cũng bật công khai xếp theo
**điểm hợp nhau** 0–100 (AI chấm, có lý do), **tìm theo tên** trong mọi người đang công khai, **chặn** và
**báo cáo** một người. Nhắn tin 1-1 và mời vào nhóm từ thẻ gợi ý hay thẻ kết quả tìm:
`docs/contract/messages.md`.

Mặc định **không** công khai. Chỉ người bật công khai mới xuất hiện trong gợi ý và tìm kiếm, và chỉ người bật
công khai mới xem được gợi ý và tìm được người khác (có qua có lại). Hồ sơ du lịch
(`docs/contract/travel-profile.md`) vẫn riêng tư: api đọc hồ sơ của người khác **chỉ** qua hai hàm
`private.companion_candidates()` (4.2) và `private.search_companions()` (4.6) trong `supabase/migrations/`. Cả hai
tự kiểm người gọi đã công khai, và bỏ người chưa công khai, người đã chặn nhau và người bị admin ẩn
(`docs/contract/admin.md` 5.9, 5.10).
api chạy mọi truy vấn dưới quyền của người gọi (vai trò `authenticated` của Postgres, kèm `sub` của token).
Test: `apps/api/tests/companions_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Thời điểm là chuỗi RFC 3339 theo UTC, có mili giây, kết thúc bằng `Z`
  (vd `2026-12-18T05:20:11.000Z`).
- Mọi endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body (nếu có): `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số), tối đa 16 KiB
  (16384 byte), là một object. Trường lạ bị bỏ qua.
- Người gọi luôn là `sub` của token. `{userId}` trên đường dẫn chỉ nói chặn hay báo cáo **ai**; nó không bao
  giờ cho thêm quyền. `{userId}` là UUID dạng có gạch, 36 ký tự.
- Chặn ẩn hai người khỏi **gợi ý bạn đồng hành** và **kết quả tìm** của nhau, và ẩn **cuộc trò chuyện 1-1** của hai người với cả
  hai: không ai gửi được tin cho người kia nữa (`docs/contract/messages.md` mục 1). Người bị chặn không được
  báo, nhưng thẻ gợi ý và cuộc trò chuyện đang có biến mất, nên họ có thể đoán mình bị chặn. Tên, giới thiệu
  và ảnh đại diện vẫn hiện ở bài đăng cộng đồng và review (`profiles` đọc công khai, `docs/contract/posts.md`).

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                   | When                                                                                                                                      | Extra member                                                                                   |
| ------------------------ | ------ | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON          | body không phải JSON hợp lệ (kể cả body rỗng)                                                                                             |                                                                                                |
| `validation`             | 400    | Invalid request         | body hoặc query sai luật ở mục 4; `{userId}` không phải UUID dạng có gạch, hoặc là chính người gọi                                                   | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body, `?q` = tham số `q` |
| `unauthenticated`        | 401    | Authentication required | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`                                            |                                                                                                |
| `profile-not-found`      | 404    | Profile not found       | 4.1: người gọi chưa lưu hồ sơ du lịch. 4.4, 4.5: không có tài khoản `{userId}` (dòng `profiles`), hoặc người gọi chưa có dòng `profiles` |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed      | method không có ở mục 4 cho đường dẫn đó. Kèm header `Allow`                                                                              |                                                                                                |
| `body-too-large`         | 413    | Request body too large  | body lớn hơn 16 KiB                                                                                                                       |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type  | endpoint có body mà `Content-Type` thiếu hoặc không phải `application/json`                                                               |                                                                                                |
| `internal`               | 500    | Internal error          | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                                                           |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable    | api chưa cấu hình database, hoặc không kết nối được                                                                                       |                                                                                                |

Model lỗi, hết giờ hay chưa cấu hình **không** là lỗi: gợi ý dùng điểm do code tính (mục 5).

## 3. Tài nguyên

### 3.1 CompanionSettings

```json
{ "isPublic": true }
```

### 3.2 Suggestion

```json
{
  "userId": "0b7e1d2c-1111-4222-8333-944455556666",
  "displayName": "Minh",
  "bio": "Mê cà phê và chụp ảnh phố cũ",
  "avatarPath": null,
  "score": 82,
  "sharedInterests": ["culture", "cafe"],
  "pace": "moderate",
  "dailyBudget": "300k_500k",
  "reasons": ["interests", "pace", "free_times"]
}
```

| Trường            | Luật                                                                                                                                          |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `userId`          | id tài khoản của người được gợi ý                                                                                                             |
| `displayName`     | `display_name` trong `profiles`                                                                                                               |
| `bio`             | giới thiệu trong `profiles`, hoặc `null`                                                                                                      |
| `avatarPath`      | đường dẫn ảnh trong bucket công khai `avatars`, hoặc `null`; web ghép URL như `author.avatarPath` của `docs/contract/posts.md`                |
| `score`           | số nguyên 0–100: mức hợp với người gọi (mục 5)                                                                                                |
| `sharedInterests` | tag sở thích cả hai cùng có, theo thứ tự tag của `docs/contract/travel-profile.md` mục 3. Có thể rỗng                                         |
| `pace`            | nhịp đi của người được gợi ý (mã ở `travel-profile.md` mục 3), hoặc `null`                                                                    |
| `dailyBudget`     | mức chi một ngày của người được gợi ý (mã khoảng, không phải số tiền), hoặc `null`                                                            |
| `reasons`         | mã lý do do **code** sinh từ dữ liệu (không phải chữ của model), theo thứ tự: `interests`, `pace`, `budget`, `free_times` (mục 5). Có thể rỗng |

### 3.3 Suggestions

```json
{ "state": "ok", "isPublic": true, "items": [Suggestion], "scoredBy": "model" }
```

| Trường     | Luật                                                                                                                                          |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `state`    | `needs-travel-profile`: người gọi chưa lưu hồ sơ du lịch. `not-public`: có hồ sơ nhưng chưa bật công khai. `ok`: đã công khai               |
| `isPublic` | người gọi đang bật công khai hay không (`false` khi chưa có hồ sơ du lịch)                                                                   |
| `items`    | tối đa 20 Suggestion, điểm cao trước (bằng điểm thì `userId` nhỏ trước). Luôn rỗng khi `state` khác `ok`                                       |
| `scoredBy` | `model` khi mọi điểm do model chấm, `rules` khi điểm do code tính (mục 5), `null` khi `items` rỗng                                            |

### 3.4 Block

```json
{ "userId": "0b7e1d2c-1111-4222-8333-944455556666", "displayName": "Minh", "blockedAt": "2026-12-18T05:20:11.000Z" }
```

### 3.5 Report

```json
{ "userId": "0b7e1d2c-1111-4222-8333-944455556666", "reason": "spam", "detail": null, "updatedAt": "2026-12-18T05:20:11.000Z" }
```

`reason`: `spam`, `harassment`, `fake_profile`, `inappropriate`, `other`. `detail`: ghi chú 1–500 ký tự, hoặc
`null`. `updatedAt`: lần báo cáo (hoặc báo cáo lại) gần nhất.

### 3.6 CompanionMatch

Một người tìm được. Như Suggestion (3.2) nhưng **không có `score`**: tìm kiếm không chấm điểm.

```json
{
  "userId": "0b7e1d2c-1111-4222-8333-944455556666",
  "displayName": "Minh",
  "bio": "Mê cà phê và chụp ảnh phố cũ",
  "avatarPath": null,
  "sharedInterests": ["culture", "cafe"],
  "pace": "moderate",
  "dailyBudget": "300k_500k",
  "reasons": ["interests", "pace", "free_times"]
}
```

Các trường theo đúng luật của mục 3.2; `sharedInterests` và `reasons` do code tính (mục 5).

### 3.7 SearchResult

```json
{ "state": "ok", "isPublic": true, "items": [CompanionMatch], "hasMore": false }
```

| Trường     | Luật                                                                                |
| ---------- | ----------------------------------------------------------------------------------- |
| `state`    | như 3.3                                                                             |
| `isPublic` | như 3.3                                                                             |
| `items`    | tối đa 20 CompanionMatch, thứ tự ở 4.6. Luôn rỗng khi `state` khác `ok`             |
| `hasMore`  | `true` khi còn người khớp ngoài `items`. Không có trang sau: người dùng gõ rõ hơn   |

## 4. Endpoint

Thứ tự kiểm tra chung, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. `{userId}` là UUID dạng có gạch → `400 validation` với `pointer` `""`
3. `{userId}` không phải chính người gọi → `400 validation` với `pointer` `""`
4. `Content-Type` → `415 unsupported-media-type`
5. Kích thước → `413 body-too-large`
6. JSON → `400 invalid-json`; JSON không phải object → `400 validation` với `pointer` `""`
7. Các trường của body, hoặc `q` của query → `400 validation`
8. Ghi → `404 profile-not-found` (mục 2)

| Đường dẫn                 | Việc                                  | `Allow` của `405` |
| ------------------------- | ------------------------------------- | ----------------- |
| `/me/companion`           | bật/tắt công khai (4.1)               | `PUT`             |
| `/companions/suggestions` | gợi ý (4.2)                           | `GET, HEAD`       |
| `/companions/search`      | tìm theo tên (4.6)                    | `GET, HEAD`       |
| `/me/blocks`              | danh sách đã chặn (4.3)               | `GET, HEAD`       |
| `/me/blocks/{userId}`     | chặn, bỏ chặn (4.4)                   | `PUT, DELETE`     |
| `/me/reports/{userId}`    | báo cáo (4.5)                         | `PUT`             |

### 4.1 `PUT /me/companion` — bật hoặc tắt hồ sơ công khai

| Trường     | Luật                              | `pointer` khi sai |
| ---------- | --------------------------------- | ----------------- |
| `isPublic` | bắt buộc; `true` hoặc `false` JSON | `/isPublic`       |

`200`: CompanionSettings vừa lưu. Gửi lại cùng giá trị không đổi gì. Tắt thì người gọi biến mất khỏi gợi ý và
kết quả tìm của mọi người ngay ở lần đọc sau. Chưa lưu hồ sơ du lịch → `404 profile-not-found`, không có gì được lưu.

### 4.2 `GET /companions/suggestions` — gợi ý bạn đồng hành

`200`: Suggestions. Không bao giờ `404`: thiếu hồ sơ hay chưa công khai là một `state`. Người được gợi ý là
người đã công khai, không phải người gọi, và không có lượt chặn nào giữa hai người (ai chặn ai cũng vậy).
Điểm luật được tính lại mỗi lần đọc; điểm model được dùng lại theo mục 5 bước 5, nên hai lần đọc chỉ ra
điểm model khác nhau khi đã hết hạn dùng lại hoặc ứng viên đã đổi. `HEAD` không gọi model.

### 4.3 `GET /me/blocks` — người gọi đã chặn ai

`200`: `{ "items": [Block] }`, chặn gần nhất trước, tối đa 200 phần tử. Không có người đã chặn người gọi.

### 4.4 `PUT /me/blocks/{userId}`, `DELETE /me/blocks/{userId}` — chặn, bỏ chặn

Không có body. `PUT`: `200` Block. Chặn người đã chặn giữ `blockedAt` cũ. Không có tài khoản `{userId}` →
`404 profile-not-found`. `DELETE`: `204`, không body; bỏ chặn người chưa chặn (hay không tồn tại) vẫn `204`.

### 4.5 `PUT /me/reports/{userId}` — báo cáo một người

| Trường   | Luật                                                                                                                                                                       | `pointer` khi sai |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| `reason` | bắt buộc; một mã ở mục 3.5                                                                                                                                                  | `/reason`         |
| `detail` | thiếu, `null`, hoặc chuỗi; bỏ khoảng trắng hai đầu, tối đa 500 ký tự, không chứa ký tự điều khiển nào ngoài xuống dòng (`\n`) và tab (`\t`). Rỗng sau khi bỏ khoảng trắng là `null` | `/detail`         |

Mọi chỗ sai được báo cùng lúc. `200`: Report. Mỗi người báo cáo một người **một lần**: báo cáo lại thay
`reason` và `detail`, `updatedAt` mới hơn. Báo cáo không chặn: web gọi thêm 4.4 nếu người dùng muốn chặn luôn.
Xử lý báo cáo là việc của admin (F9); không endpoint nào ở đây đọc báo cáo của người khác.

### 4.6 `GET /companions/search?q=` — tìm người theo tên

| Tham số | Luật                                                                                                         | `pointer` khi sai |
| ------- | ------------------------------------------------------------------------------------------------------------ | ----------------- |
| `q`     | bắt buộc; sau khi bỏ khoảng trắng hai đầu dài 2–40 ký tự (code point), không chứa ký tự điều khiển (Unicode Cc) | `?q`              |

`q` lặp lại thì lấy giá trị cuối; tham số lạ bị bỏ qua. Kiểm theo thứ tự: đăng nhập → `q` → đọc.

`200`: SearchResult. Không bao giờ `404`: thiếu hồ sơ hay chưa công khai là một `state`. Tìm trong **mọi** người
đang công khai, không chỉ người được gợi ý; không bao giờ có người gọi, người có lượt chặn với người gọi (ai chặn
ai cũng vậy), hay người bị admin ẩn.

- Độ dài đếm trên `q` đã bỏ khoảng trắng hai đầu. Sau đó mỗi cụm khoảng trắng Unicode (White_Space, kể cả khoảng
  trắng không ngắt) bên trong `q` gộp thành một dấu cách; `displayName` khi so cũng bỏ khoảng trắng hai đầu và gộp
  như vậy.
- So với `displayName`, không phân biệt hoa thường và dấu (`đ` = `d`). `q` tách thành từ theo dấu cách; **mọi**
  từ phải có trong tên, ở vị trí nào cũng được. `%`, `_` là chữ thường, không phải ký tự đại diện.
- `q` chỉ gồm dấu (bỏ dấu xong là rỗng) đúng luật nhưng không khớp ai: `items` rỗng.
- Thứ tự: tên bắt đầu bằng cả cụm `q` trước, rồi theo tên đã bỏ dấu, rồi `userId` nhỏ trước.
- Không gọi model, không có điểm. api không ghi `q` vào log ở mức log mặc định.

## 5. Chấm điểm

Hai người A (người gọi) và B. Code luôn tính **điểm luật** (0–100, số nguyên):

| Phần         | Tối đa | Cách tính                                                                                                                       | Lý do         |
| ------------ | ------ | ------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| sở thích     | 60     | 60 × (số tag chung) / (số tag của cả hai gộp lại), làm tròn nửa lên; 0 khi cả hai không có tag nào                                | `interests` khi có ít nhất một tag chung |
| nhịp đi      | 15     | cùng mã 15; liền nhau (`relaxed`–`moderate`, `moderate`–`packed`) 7; khác hơn, hay một bên `null`: 0                           | `pace` khi cùng mã |
| mức chi      | 15     | cùng mã 15; liền nhau theo thứ tự `under_300k`, `300k_500k`, `500k_1m`, `over_1m`: 7; khác hơn, hay một bên `null`: 0           | `budget` khi cùng mã |
| giờ rảnh     | 10     | 10 khi có ít nhất một mã chung, không thì 0                                                                                      | `free_times` khi có mã chung |

Rồi:

1. Lấy tối đa 100 ứng viên từ database, giữ 30 ứng viên có điểm luật cao nhất (bằng điểm thì `userId` nhỏ trước).
2. Khi api có model (`LLM_GATEWAY_*`, như Agent), gửi **một** request, chờ tối đa **15 giây** (một lần tải
   trang không chờ được lâu hơn), không thử lại. Model chỉ nhận mã sở thích, nhịp đi, mức chi, giờ rảnh của
   A và của từng ứng viên, với id tạm `c1`, `c2`…: không tên, không giới thiệu, không uuid. Model trả
   `{"scores": [{"id": "c1", "score": 80}, ...]}`; chỉ lấy số nguyên, kẹp vào 0–100, bỏ id lạ.
3. Model cho điểm **mọi** ứng viên được gửi → `scoredBy: "model"` với điểm đó. Không có model, model lỗi, hết
   giờ, hay thiếu điểm của một ứng viên → `scoredBy: "rules"` với điểm luật của mọi ứng viên.
4. Xếp theo điểm, trả 20 người đầu. `reasons` và `sharedInterests` luôn do code tính, kể cả khi model chấm.
5. Điểm model của cùng người gọi và cùng ứng viên được dùng lại tối đa **10 phút**, không gọi model lại.
   "Cùng ứng viên" là cùng danh sách gửi ở bước 2 (cùng người, cùng mã) và cùng mã của A: ai đó chặn, bỏ
   chặn, công khai, ẩn hay đổi hồ sơ du lịch làm danh sách đổi, và lần đọc sau gọi model lại. Chỉ điểm khi
   model chấm đủ (bước 3) được dùng lại; lần rơi về điểm luật thì không.

Request tới model ở đây **không** được ghi vào nhật ký prompt của Agent (`AGENT_PROMPT_LOG`,
`docs/contract/agent.md` mục 4.9): nhật ký đó chỉ có lượt của Agent.

## 6. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, mã lý do, mã báo cáo hay `type` lỗi. Client bỏ qua trường
lạ, hiện được mã lạ, và xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 18 Dec 2026 | Bản đầu. |
| 18 Dec 2026 | Mục 5 bước 5: điểm model được dùng lại tối đa 10 phút; `HEAD` không gọi model. |
| 19 Dec 2026 | Có nhắn tin 1-1 (`docs/contract/messages.md`). Mục 1: chặn cũng ẩn cuộc trò chuyện của hai người và dừng nhắn tin. |
| 23 Dec 2026 | Thêm tìm người theo tên: 3.6, 3.7, 4.6 (`GET /companions/search`). Chặn và tắt công khai cũng ẩn khỏi kết quả tìm. |
