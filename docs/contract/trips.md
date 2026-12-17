# Nhóm đi chơi (`/trips`) — contract, version 1

Một **trip** là nhóm cùng đi (F4 của brief, mục 4): một tổng ngân sách cho cả nhóm, mỗi thành viên tự đặt
mức chi tối đa của riêng mình (cap), và người khác vào nhóm bằng link mời. Lịch được lưu vào nhóm qua
`tripId` của `docs/contract/itineraries.md` (mục 3.2 "Lưu vào nhóm"): bộ luật dùng `budgetVnd` của trip cho
luật `over-group-budget` và cap thấp nhất trong các thành viên cho luật `over-budget`. Các thành viên đọc lịch
ở `GET /trips/{tripId}/itineraries` (mục 4.7 của file đó). (`POST /plans/{planId}/save` của
`docs/contract/save-plan.md`, với luật `over-member-cap` / `over-trip-budget`, đã ngừng từ PA#3.)

api chạy mọi truy vấn dưới quyền của người gọi (vai trò `authenticated` của Postgres kèm `sub` của token),
nên RLS và quyền cột trong `supabase/migrations/*_create_trips.sql` là lớp chặn cuối: một người không đọc
được trip mình không ở trong, và không ghi được cap của người khác, kể cả khi gọi thẳng Supabase bằng
anon key.
Test: `apps/api/tests/trips_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Id là UUID chữ thường có gạch (36 ký tự). Thời điểm là chuỗi RFC 3339 theo
  UTC, có mili giây, kết thúc bằng `Z`.
- Mọi endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body (`POST`, `PATCH`, `PUT`): `Content-Type: application/json` (không phân biệt hoa thường, được kèm
  tham số như `; charset=utf-8`), tối đa 16 KiB (16384 byte), là một object. `POST /trips/{tripId}/invite`
  không cần body.
- Người gọi luôn là `sub` của token. `{userId}` trên đường dẫn và `userId` trong body chỉ dùng để nói
  cap của ai, ai bị mời ra hay ai nhận quyền; chúng không bao giờ cho thêm quyền.
- Tiền là số nguyên VND từ 0 đến 2⁵³−1 (9007199254740991), tên trường kết thúc bằng `Vnd`.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                    | When                                                                                                                         | Extra member                                                                                   |
| ------------------------ | ------ | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON           | body không phải JSON hợp lệ (kể cả body rỗng ở endpoint cần body)                                                            |                                                                                                |
| `validation`             | 400    | Invalid request          | body sai luật của endpoint, hoặc `{tripId}`/`{userId}` không phải UUID dạng có gạch                                         | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body |
| `unauthenticated`        | 401    | Authentication required  | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`                               |                                                                                                |
| `not-trip-owner`         | 403    | Not the trip's owner     | người gọi là thành viên nhưng không phải người tạo trip, mà đổi tên/tổng ngân sách (4.4), tạo link mời mới (4.6), mời người khác ra (4.8), chuyển quyền (4.9) hoặc xoá trip (4.10) |                                                                                                |
| `not-own-cap`            | 403    | Not your own cap         | người gọi là thành viên, nhưng `{userId}` không phải chính họ (4.5). Không ai đặt được cap thay người khác, kể cả người tạo  |                                                                                                |
| `trip-not-found`         | 404    | Trip not found           | không có trip đó, **hoặc người gọi không phải thành viên** (cùng một câu trả lời, để người ngoài không biết trip có tồn tại)  |                                                                                                |
| `profile-not-found`      | 404    | Profile not found        | tạo hoặc vào trip mà tài khoản chưa có dòng `profiles` (tạo lúc đăng ký), nên không có tên để hiện trong nhóm               |                                                                                                |
| `invite-not-found`       | 404    | Invite not found         | `token` của 4.7 không khớp link mời đang dùng của trip nào (sai, hoặc đã bị thay bằng link mới ở 4.6)                        |                                                                                                |
| `member-not-found`       | 404    | Member not found         | người tạo mời ra (4.8) hoặc chuyển quyền cho (4.9) một `userId` không phải thành viên của trip                              |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed       | method không có trong bảng của mục 4. Kèm header `Allow`                                                                     |                                                                                                |
| `trip-full`              | 409    | Trip is full             | vào trip đã có 8 thành viên                                                                                                  |                                                                                                |
| `owner-cannot-leave`     | 409    | Owner cannot leave       | người tạo tự rời trip (4.8). Phải chuyển quyền (4.9) hoặc xoá trip (4.10) trước                                              |                                                                                                |
| `invite-expired`         | 410    | Invite expired           | `token` đúng nhưng đã quá `expiresAt` (7 ngày sau khi tạo)                                                                   |                                                                                                |
| `body-too-large`         | 413    | Request body too large   | body lớn hơn 16 KiB                                                                                                          |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type   | endpoint cần body mà `Content-Type` thiếu hoặc không phải `application/json`                                                  |                                                                                                |
| `internal`               | 500    | Internal error           | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                                              |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable     | api chưa cấu hình database, hoặc không kết nối được                                                                          |                                                                                                |

## 3. Tài nguyên: Trip

```json
{
  "id": "7a3e9c10-55b2-4d7e-9f00-3c2b1a0d9e8f",
  "name": "Cuối tuần Sài Gòn",
  "ownerId": "1b4e28ba-2fa1-4d3b-9a5e-0c8f7b6a5d4c",
  "budgetVnd": 4000000,
  "lowestCapVnd": 800000,
  "members": [
    {
      "userId": "1b4e28ba-2fa1-4d3b-9a5e-0c8f7b6a5d4c",
      "displayName": "Linh",
      "avatarPath": "1b4e28ba-2fa1-4d3b-9a5e-0c8f7b6a5d4c/7c9e6679-7425-40de-944b-e07fc1f90ae7.jpg",
      "capVnd": null,
      "isOwner": true,
      "isMe": true
    },
    {
      "userId": "9c1d2e3f-4a5b-4c6d-8e7f-0a1b2c3d4e5f",
      "displayName": "An",
      "avatarPath": null,
      "capVnd": 800000,
      "isOwner": false,
      "isMe": false
    }
  ],
  "invite": { "token": "q8Zf3k1Lw0bXv9TnR2mYc7HsD4aJ6uPe5GiKoN1tQxE", "expiresAt": "2026-12-16T03:15:20.123Z" },
  "createdAt": "2026-12-09T03:15:20.123Z"
}
```

| Trường                 | Luật                                                                                                                      |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `name`                 | 1–80 ký tự (đã bỏ khoảng trắng hai đầu), không có ký tự điều khiển (U+0000–U+001F, U+007F–U+009F)                         |
| `ownerId`              | người tạo trip, hoặc người được chuyển quyền (4.9); luôn là một thành viên và không rời được trip khi còn giữ quyền      |
| `budgetVnd`            | tổng ngân sách của cả nhóm, chỉ người tạo đổi được                                                                        |
| `lowestCapVnd`         | cap nhỏ nhất trong các thành viên, `null` khi chưa ai đặt cap. Là giới hạn mỗi người của validator (`over-budget`, `docs/contract/itineraries.md`) |
| `members`              | 1–8 thành viên, theo thứ tự vào nhóm (người tạo đầu tiên)                                                                 |
| `members[].displayName` | `display_name` trong `profiles`. Không bao giờ có email                                                                  |
| `members[].avatarPath` | `avatar_path` trong `profiles`: đường dẫn ảnh đại diện trong bucket công khai `avatars` (`<userId>/<tên file>`), `null` khi chưa có ảnh. Web ghép thành URL công khai của Supabase Storage, như `author.avatarPath` của `docs/contract/posts.md` |
| `members[].capVnd`     | cap của người đó, `null` = chưa đặt (chỉ bị giới hạn bởi `budgetVnd`). Mọi thành viên đều thấy cap của nhau                |
| `members[].isMe`       | `true` đúng ở dòng của người gọi                                                                                          |
| `invite`               | link mời đang dùng: `token` (43 ký tự base64url, ngẫu nhiên 32 byte) và `expiresAt` (7 ngày sau khi tạo). `null` khi link đã hết hạn. Mọi thành viên đều thấy, để ai cũng chia sẻ được. Web ghép thành `<origin>/trips/join/<token>`. Chỉ database sinh token và hạn: không ai, kể cả người tạo gọi thẳng Supabase, tự đặt được hai giá trị này |

Thành viên: người tạo, và người đã vào bằng link mời (4.7). Một thành viên tự rời trip, người tạo mời một
thành viên ra (4.8), chuyển quyền người tạo cho thành viên khác (4.9) hoặc xoá cả trip (4.10). Chưa có mời bằng
email.

**Ra khỏi trip là mất lịch đã lưu vào trip.** Rời trip hay bị mời ra (4.8) thì mọi lịch mà người đó đã lưu vào
trip (`tripId` của `docs/contract/itineraries.md`) bị xoá hẳn, cùng các điểm dừng của chúng; lịch riêng của họ
(không có `tripId`) không đổi. Xoá trip (4.10) xoá mọi lịch đã lưu vào trip, của mọi thành viên. Không khôi phục
được. Người đã ra vẫn vào lại được bằng link mời còn hạn (4.7), như một thành viên mới, không có cap.

**Thay đổi trip là thay đổi lịch.** Như `itineraries.md` mục 3.2 ("Thay đổi nhóm là thay đổi lịch"): một người
vào nhóm, `budgetVnd` đổi hay một cap đổi thì mỗi lần đọc lịch của nhóm, bộ luật chạy lại với giá trị hiện tại;
lịch có thể có `over-budget` / `over-group-budget` và `complete` = `false` cho tới khi được sửa và lưu lại.

## 4. Endpoint

| Method và đường dẫn                        | Làm gì                                     | `Allow` khi sai method |
| ------------------------------------------ | ------------------------------------------ | ---------------------- |
| `POST /trips`                              | tạo trip, người gọi là người tạo (4.1)     | `GET, HEAD, POST`      |
| `GET /trips`                               | các trip của người gọi (4.2)               | `GET, HEAD, POST`      |
| `GET /trips/{tripId}`                      | một trip (4.3)                             | `GET, HEAD, PATCH, DELETE` |
| `PATCH /trips/{tripId}`                    | đổi tên, tổng ngân sách (4.4)              | `GET, HEAD, PATCH, DELETE` |
| `PUT /trips/{tripId}/members/{userId}/cap` | đặt cap của chính mình (4.5)               | `PUT`                  |
| `POST /trips/{tripId}/invite`              | link mời mới, link cũ hết dùng (4.6)       | `POST`                 |
| `POST /trips/join`                         | vào trip bằng link mời (4.7)               | `POST`                 |
| `DELETE /trips/{tripId}/members/{userId}`  | rời trip, hoặc mời một thành viên ra (4.8) | `DELETE`               |
| `PUT /trips/{tripId}/owner`                | chuyển quyền người tạo (4.9)               | `PUT`                  |
| `DELETE /trips/{tripId}`                   | xoá trip (4.10)                            | `GET, HEAD, PATCH, DELETE` |

`HEAD` trả như `GET` nhưng không có body. Một lỗi của `HEAD` cũng không có body.

### 4.1 `POST /trips`

| Trường      | Luật                                   | `pointer` khi sai |
| ----------- | -------------------------------------- | ----------------- |
| `name`      | chuỗi, 1–80 ký tự sau khi bỏ khoảng trắng hai đầu, không có ký tự điều khiển (U+0000–U+001F, U+007F–U+009F) | `/name`  |
| `budgetVnd` | số nguyên 0–9007199254740991           | `/budgetVnd`      |

Thứ tự kiểm tra: 1. đăng nhập → `401`; 2. `Content-Type` → `415`; 3. kích thước → `413`; 4. JSON → `400
invalid-json`; 5. các trường → `400 validation` (mọi chỗ sai cùng lúc, theo thứ tự bảng); 6. tài khoản có
dòng `profiles` → `404 profile-not-found`.

`201`: Trip vừa tạo. Người gọi là thành viên duy nhất, `capVnd` `null`, và trip đã có link mời 7 ngày.
Không có `Idempotency-Key`: gửi lại tạo thêm một trip.

### 4.2 `GET /trips`

`200`: `{ "trips": [Trip, ...] }`, các trip mà người gọi là thành viên, mới tạo trước, tối đa 50.

### 4.3 `GET /trips/{tripId}`

Thứ tự: 1. đăng nhập → `401`; 2. `{tripId}` → `400 validation` (`pointer` `""`); 3. thành viên →
`404 trip-not-found`. `200`: Trip.

### 4.4 `PATCH /trips/{tripId}`

Body có ít nhất một trong `name`, `budgetVnd` (luật như 4.1). Thiếu cả hai là `validation` với `pointer` `""`.

Thứ tự: 1. đăng nhập; 2. `{tripId}`; 3. `Content-Type`; 4. kích thước; 5. JSON; 6. các trường;
7. thành viên → `404 trip-not-found`; 8. người tạo → `403 not-trip-owner`. `200`: Trip sau khi đổi.

### 4.5 `PUT /trips/{tripId}/members/{userId}/cap`

| Trường   | Luật                                              | `pointer` khi sai |
| -------- | ------------------------------------------------- | ----------------- |
| `capVnd` | `null` (bỏ cap) hoặc số nguyên 0–9007199254740991 | `/capVnd`         |

Thứ tự: 1. đăng nhập; 2. `{tripId}` và `{userId}`; 3. `Content-Type`; 4. kích thước; 5. JSON;
6. các trường; 7. thành viên → `404 trip-not-found`; 8. `{userId}` là chính người gọi →
`403 not-own-cap`. Bước 8 trả `403` dù `{userId}` có trong trip hay không: người gọi đã thấy danh sách
thành viên, nên không lộ gì thêm. `200`: Trip sau khi đổi. Gửi lại cùng body cho cùng kết quả.

### 4.6 `POST /trips/{tripId}/invite`

Thứ tự: 1. đăng nhập; 2. `{tripId}`; 3. thành viên → `404 trip-not-found`; 4. người tạo →
`403 not-trip-owner`. Body (nếu có) bị bỏ qua. `200`: Trip với `invite` mới, hạn 7 ngày tính từ bây giờ.
Token cũ không vào được nữa (`404 invite-not-found`).

### 4.7 `POST /trips/join`

| Trường  | Luật                     | `pointer` khi sai |
| ------- | ------------------------ | ----------------- |
| `token` | chuỗi, 1–100 ký tự, chỉ gồm `A–Z`, `a–z`, `0–9`, `-`, `_` (bảng chữ base64url) | `/token`          |

Thứ tự: 1. đăng nhập; 2. `Content-Type`; 3. kích thước; 4. JSON; 5. các trường; 6. tài khoản có dòng
`profiles` → `404 profile-not-found`; 7. token khớp link đang dùng của một trip → `404 invite-not-found`;
8. chưa hết hạn → `410 invite-expired`; 9. người gọi đã là thành viên → `200` Trip, không đổi gì;
10. trip chưa đủ 8 người → `409 trip-full`. `200`: Trip sau khi vào, người gọi ở cuối `members` với
`capVnd` `null`.

Gửi lại sau khi đã vào trả `200` như bước 9, nên client thử lại được.

### 4.8 `DELETE /trips/{tripId}/members/{userId}`

`{userId}` là chính người gọi: **rời trip**. `{userId}` là người khác: **mời ra**, chỉ người tạo làm được.
Không có body (nếu có thì bị bỏ qua).

Thứ tự: 1. đăng nhập; 2. `{tripId}` và `{userId}` → `400 validation` (`pointer` `""`); 3. thành viên →
`404 trip-not-found`; rồi

- `{userId}` là người gọi: 4. người gọi là người tạo → `409 owner-cannot-leave`. `204`, không có body:
  người gọi không còn đọc được trip.
- `{userId}` là người khác: 4. người gọi là người tạo → `403 not-trip-owner`; 5. `{userId}` là thành viên →
  `404 member-not-found`. `200`: Trip sau khi người đó ra.

Lịch người ra đã lưu vào trip bị xoá trong cùng một transaction (mục 3, "Ra khỏi trip là mất lịch đã lưu vào
trip"). Gửi lại sau khi đã ra: rời trip trả `404 trip-not-found` (bước 3), mời ra trả `404 member-not-found`
(bước 5); không có gì đổi thêm.

### 4.9 `PUT /trips/{tripId}/owner`

| Trường   | Luật                            | `pointer` khi sai |
| -------- | ------------------------------- | ----------------- |
| `userId` | chuỗi, UUID 36 ký tự có gạch    | `/userId`         |

Thứ tự: 1. đăng nhập; 2. `{tripId}`; 3. `Content-Type`; 4. kích thước; 5. JSON; 6. các trường;
7. thành viên → `404 trip-not-found`; 8. người tạo → `403 not-trip-owner`; 9. `userId` là thành viên →
`404 member-not-found`. `200`: Trip với `ownerId` là `userId`. Người tạo cũ vẫn là thành viên, giữ cap của
mình, và từ giờ rời trip được (4.8). Link mời không đổi. `userId` là chính người gọi: `200`, không đổi gì.

### 4.10 `DELETE /trips/{tripId}`

Thứ tự: 1. đăng nhập; 2. `{tripId}`; 3. thành viên → `404 trip-not-found`; 4. người tạo →
`403 not-trip-owner`. Body (nếu có) bị bỏ qua. `204`, không có body. Trip, các thành viên, link mời và mọi
lịch đã lưu vào trip bị xoá (mục 3). Gửi lại trả `404 trip-not-found`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào Trip, thêm endpoint hay `type` lỗi. Client
bỏ qua trường lạ và xử lý `type` lạ theo `status`.

| Ngày       | Thay đổi                                                                                                   |
| ---------- | ---------------------------------------------------------------------------------------------------------- |
| 2026-12-11 | `name` không nhận ký tự điều khiển và `token` chỉ nhận chữ base64url (trước đây trả `500`, giờ `400 validation`). Token và hạn link chỉ do database sinh |
| 2026-12-16 | Thêm `members[].avatarPath` để thành viên thấy ảnh đại diện của nhau. Không breaking: trường mới |
| 2026-12-16 | Rời trip và mời ra (4.8), chuyển quyền (4.9), xoá trip (4.10); lỗi `member-not-found`, `owner-cannot-leave`. Ra khỏi trip xoá lịch người đó đã lưu vào trip; xoá trip xoá mọi lịch của trip (trước đây lịch chỉ rời nhóm) |
