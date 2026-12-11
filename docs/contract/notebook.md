# Sổ địa điểm (`/me/notebook`, `/me/saved-places`, `/me/visits`, `/places/{placeId}/reviews`) — contract, version 1

Sổ địa điểm (F3): người dùng **lưu** nơi muốn đi, **check-in** nơi đã đến, và **chấm 1–5 sao** cho nơi đã
check-in. Sổ (nơi đã lưu, nơi đã đi, ghi chú) là **riêng tư**: mỗi người chỉ đọc và ghi sổ của chính mình.
Chỉ review là **công khai**, hiện trên trang chi tiết địa điểm kèm tên hiển thị và ảnh đại diện của người viết.

api chỉ trả id địa điểm và dữ liệu của sổ; tên, ảnh, quận, giá web đọc từ bảng `places` như hiện nay. api chạy
mọi truy vấn **dưới quyền của người gọi** (vai trò `authenticated` hoặc `anon` của Postgres, kèm `sub` của
token), nên RLS trong `supabase/migrations/*_create_notebook.sql` vẫn là lớp chặn cuối.
Test: `apps/api/tests/notebook_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Thời điểm là chuỗi RFC 3339 theo UTC, có mili giây, kết thúc bằng `Z`
  (vd `2026-12-11T05:20:11.000Z`).
- Đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`. Endpoint ghi "khách được" chạy không cần
  header; **có header mà token sai hay hết hạn thì vẫn là `401`**, không bị coi là khách.
- Body (nếu có): `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số), tối đa 16 KiB
  (16384 byte), là một object. Trường lạ bị bỏ qua.
- `placeId` chỉ nằm trên **đường dẫn**: `p` và đúng 3 chữ số (vd `p001`). Dạng khác, hoặc không có địa điểm đó,
  là `404 place-not-found`. Không endpoint nào nhận `placeId` trong body.
- Người gọi luôn là `sub` của token. Không có id người dùng trên đường dẫn hay trong body.
- Mỗi người có tối đa **một** lần check-in và **một** review cho mỗi địa điểm.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                   | When                                                                                                    | Extra member                                                                                   |
| ------------------------ | ------ | ----------------------- | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON          | body không phải JSON hợp lệ (kể cả body rỗng)                                                           |                                                                                                |
| `validation`             | 400    | Invalid request         | body sai luật ở mục 4                                                                                   | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body |
| `unauthenticated`        | 401    | Authentication required | thiếu token ở endpoint cần đăng nhập, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer` |                                                                                                |
| `place-not-found`        | 404    | Place not found         | `placeId` trên đường dẫn sai dạng, hoặc không có địa điểm đó                                            |                                                                                                |
| `profile-not-found`      | 404    | Profile not found       | ghi vào sổ khi tài khoản chưa có hồ sơ người dùng (dòng `profiles`)                                     |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed      | method không có ở mục 4 cho đường dẫn đó. Kèm header `Allow`                                            |                                                                                                |
| `checkin-required`       | 409    | Check-in required       | viết review cho nơi người gọi chưa check-in                                                             |                                                                                                |
| `body-too-large`         | 413    | Request body too large  | body lớn hơn 16 KiB                                                                                     |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type  | endpoint có body mà `Content-Type` thiếu hoặc không phải `application/json`                             |                                                                                                |
| `internal`               | 500    | Internal error          | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                         |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable    | api chưa cấu hình database, hoặc không kết nối được                                                     |                                                                                                |

## 3. Tài nguyên

### 3.1 SavedPlace

```json
{ "placeId": "p001", "savedAt": "2026-12-11T05:20:11.000Z" }
```

### 3.2 Visit

```json
{
  "placeId": "p002",
  "visitedAt": "2026-12-08T03:10:00.000Z",
  "note": "Đi với nhóm lớp, đông vào buổi sáng",
  "review": { "rating": 4, "body": "Không gian rất chill, đồ uống ngon.", "updatedAt": "2026-12-09T12:00:00.000Z" }
}
```

| Trường      | Luật                                                                                          |
| ----------- | --------------------------------------------------------------------------------------------- |
| `visitedAt` | lúc check-in **lần đầu**; check-in lại không đổi                                              |
| `note`      | ghi chú lúc check-in, 1–200 ký tự, hoặc `null`                                                |
| `review`    | Review của người gọi cho nơi này, hoặc `null` khi chưa viết                                   |

### 3.3 Review

```json
{ "rating": 4, "body": "Không gian rất chill, đồ uống ngon.", "updatedAt": "2026-12-09T12:00:00.000Z" }
```

| Trường      | Luật                                       |
| ----------- | ------------------------------------------ |
| `rating`    | số nguyên 1–5                              |
| `body`      | nhận xét 1–500 ký tự, hoặc `null`          |
| `updatedAt` | lần viết (hoặc viết lại) gần nhất          |

### 3.4 PlaceReviews

```json
{
  "average": 4.5,
  "count": 2,
  "reviews": [
    {
      "rating": 5,
      "body": "Rất đáng để ghé thăm.",
      "updatedAt": "2026-12-09T12:00:00.000Z",
      "author": { "id": "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22", "displayName": "Linh", "avatarPath": null, "isVerifiedBusiness": false }
    }
  ]
}
```

| Trường    | Luật                                                                                                       |
| --------- | ---------------------------------------------------------------------------------------------------------- |
| `average` | trung bình `rating` của **mọi** review của địa điểm, làm tròn 1 chữ số thập phân trên server; `null` khi chưa có review. Không phải tiền |
| `count`   | số review của địa điểm, số nguyên ≥ 0                                                                      |
| `reviews` | 20 review viết (hoặc viết lại) gần nhất, mới trước                                                         |
| `author`  | Author của `docs/contract/posts.md` mục 3                                                                  |

## 4. Endpoint

Thứ tự kiểm tra chung, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. `placeId` trên đường dẫn đúng dạng và có địa điểm đó → `404 place-not-found`
3. `Content-Type` → `415 unsupported-media-type`
4. Kích thước → `413 body-too-large`
5. JSON → `400 invalid-json`; JSON không phải object → `400 validation` với `pointer` `""`
6. Các trường → `400 validation`
7. Đã check-in (chỉ review) → `409 checkin-required`
8. Ghi; tài khoản chưa có hồ sơ người dùng → `404 profile-not-found`

### 4.1 `GET /me/notebook` — sổ của người gọi (cần đăng nhập)

`200`: `{ "saved": [SavedPlace], "visits": [Visit] }`. Mỗi mảng mới trước cũ sau (`savedAt`, `visitedAt`), tối
đa 150 phần tử (cả hệ thống có 150 địa điểm). Một nơi đã check-in vẫn nằm trong `saved` nếu đã lưu: check-in
không bỏ lưu.

### 4.2 `PUT /me/saved-places/{placeId}`, `DELETE /me/saved-places/{placeId}` — lưu, bỏ lưu (cần đăng nhập)

Không có body. `204`, không body. Lặp lại không đổi gì: lưu nơi đã lưu giữ `savedAt` cũ, bỏ lưu nơi chưa lưu
vẫn là `204`.

### 4.3 `PUT /me/visits/{placeId}` — check-in (cần đăng nhập)

Body **bắt buộc**, là object; `{}` hợp lệ.

| Trường | Luật                                                                                                     | `pointer` khi sai |
| ------ | -------------------------------------------------------------------------------------------------------- | ----------------- |
| `note` | thiếu, `null`, hoặc chuỗi; bỏ khoảng trắng hai đầu, tối đa 200 ký tự, không chứa ký tự điều khiển nào ngoài xuống dòng (`\n`) và tab (`\t`) (vd NUL). Rỗng sau khi bỏ khoảng trắng là `null` | `/note`           |

`200`: Visit. Lần đầu: `visitedAt` là lúc này. Đã check-in rồi: `visitedAt` giữ nguyên, `note` được thay bằng
giá trị mới (thiếu hay `null` là xoá ghi chú), `review` giữ nguyên.

### 4.4 `PUT /me/visits/{placeId}/review` — viết hoặc viết lại review (cần đăng nhập)

| Trường   | Luật                                                                                                     | `pointer` khi sai |
| -------- | -------------------------------------------------------------------------------------------------------- | ----------------- |
| `rating` | bắt buộc; số nguyên JSON 1–5 (`4.5`, `"5"` đều sai)                                                      | `/rating`         |
| `body`   | thiếu, `null`, hoặc chuỗi; bỏ khoảng trắng hai đầu, tối đa 500 ký tự, không chứa ký tự điều khiển nào ngoài xuống dòng (`\n`) và tab (`\t`) (vd NUL). Rỗng sau khi bỏ khoảng trắng là `null` | `/body`           |

Mọi chỗ sai được báo cùng lúc. Chưa check-in nơi này → `409 checkin-required`, không có gì được lưu.
`200`: Review. Viết lại thì thay `rating` và `body`, `updatedAt` mới hơn.

### 4.5 `GET /places/{placeId}/reviews` — review của một địa điểm (khách được)

`200`: PlaceReviews.

`Allow` của `405`: `/me/notebook` → `GET, HEAD`; `/me/saved-places/{placeId}` → `PUT, DELETE`;
`/me/visits/{placeId}` → `PUT`; `/me/visits/{placeId}/review` → `PUT`; `/places/{placeId}/reviews` → `GET, HEAD`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên hay `type` lỗi (vd huỷ check-in, xoá review). Client bỏ qua
trường lạ và xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 11 Dec 2026 | Bản đầu. |
