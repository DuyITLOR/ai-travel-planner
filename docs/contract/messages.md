# Nhắn tin 1-1 (`/messages`) — contract, version 1

Nhắn tin (F8): từ thẻ gợi ý bạn đồng hành (`docs/contract/companions.md`), người dùng **nhắn tin 1-1** với một
người và **mời người đó vào một nhóm** (trip của `docs/contract/trips.md`) mình đang ở. Lời mời dùng link mời
đang dùng của trip (trips.md 4.7): người nhận bấm "Vào nhóm" là vào bằng `/trips/join/<token>`, không có đường
vào nhóm nào khác.

api chạy mọi truy vấn dưới quyền của người gọi (vai trò `authenticated` của Postgres, kèm `sub` của token).
Bảng `public.direct_messages` chỉ ghi được qua các hàm `private.send_message` và `private.send_trip_invite`
của `supabase/migrations/*_create_direct_messages.sql`; RLS chỉ cho đọc tin mình gửi hoặc nhận, giữa hai người
không chặn nhau. Web nhận tin mới qua Supabase Realtime (sự kiện `INSERT` của bảng đó, cùng RLS).
Test: `apps/api/tests/messages_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Thời điểm là chuỗi RFC 3339 theo UTC, có mili giây, kết thúc bằng `Z`
  (vd `2026-12-19T05:20:11.000Z`).
- Mọi endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body (nếu có): `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số), tối đa 16 KiB
  (16384 byte), là một object. Trường lạ bị bỏ qua.
- Người gọi luôn là `sub` của token. `{userId}` trên đường dẫn chỉ nói trò chuyện với **ai**; nó không bao giờ
  cho thêm quyền. `{userId}` là UUID dạng có gạch, 36 ký tự, và không phải chính người gọi.
- **Ai nhắn được ai.** Người gọi nhắn được (và đọc được cuộc trò chuyện với) `{userId}` khi: `{userId}` có tài
  khoản (dòng `profiles`), không có lượt chặn nào giữa hai người (ai chặn ai cũng vậy), và **hoặc** cả hai đang
  bật hồ sơ công khai (companions.md 4.1), **hoặc** hai người đã có ít nhất một tin với nhau. Ngoài ra là
  `404 recipient-not-found`, cùng một câu trả lời cho mọi trường hợp: người bị chặn không phân biệt được với
  "không có tài khoản".
- **Chặn** (companions.md 4.4, chiều nào cũng vậy) làm cuộc trò chuyện biến mất với cả hai: không còn trong 4.1,
  4.2 trả `404 recipient-not-found`, không gửi được, Realtime không gửi tin của cặp đó nữa. Tin cũ không bị
  xoá: bỏ chặn thì cuộc trò chuyện hiện lại. Người bị chặn không được báo, nhưng một cuộc trò chuyện đang có
  biến mất khỏi danh sách của họ, nên họ có thể đoán mình bị chặn (như khi thẻ gợi ý biến mất).

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                   | When                                                                                                                               | Extra member                                                                                   |
| ------------------------ | ------ | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON          | body không phải JSON hợp lệ (kể cả body rỗng)                                                                                      |                                                                                                |
| `validation`             | 400    | Invalid request         | body hay `?before` sai luật ở mục 4; `{userId}` không phải UUID dạng có gạch, hoặc là chính người gọi                              | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body |
| `unauthenticated`        | 401    | Authentication required | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`                                     |                                                                                                |
| `profile-not-found`      | 404    | Profile not found       | 4.3, 4.4: người gọi chưa có dòng `profiles` (tạo lúc đăng ký), nên không có tên để hiện cho người nhận                             |                                                                                                |
| `recipient-not-found`    | 404    | Recipient not found     | 4.2, 4.3, 4.4: không nhắn được `{userId}` (mục 1, "Ai nhắn được ai"): không có tài khoản, có chặn, hoặc chưa được phép nhắn         |                                                                                                |
| `trip-not-found`         | 404    | Trip not found          | 4.4: không có trip `tripId`, **hoặc người gọi không phải thành viên** (cùng một câu trả lời, như trips.md)                         |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed      | method không có ở mục 4 cho đường dẫn đó. Kèm header `Allow`                                                                       |                                                                                                |
| `trip-full`              | 409    | Trip is full            | 4.4: trip đã có 8 thành viên                                                                                                       |                                                                                                |
| `invite-expired`         | 410    | Invite expired          | 4.4: link mời đang dùng của trip đã quá hạn 7 ngày. Người tạo trip làm link mới (trips.md 4.6) rồi mời lại                         |                                                                                                |
| `body-too-large`         | 413    | Request body too large  | body lớn hơn 16 KiB                                                                                                                |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type  | endpoint có body mà `Content-Type` thiếu hoặc không phải `application/json`                                                        |                                                                                                |
| `internal`               | 500    | Internal error          | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                                                    |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable    | api chưa cấu hình database, hoặc không kết nối được                                                                                |                                                                                                |

## 3. Tài nguyên

### 3.1 User

```json
{ "userId": "0b7e1d2c-1111-4222-8333-944455556666", "displayName": "Minh", "avatarPath": null }
```

`displayName` là `display_name` trong `profiles`; `avatarPath` là đường dẫn ảnh trong bucket công khai `avatars`,
hoặc `null` (web ghép URL như `author.avatarPath` của `docs/contract/posts.md`).

### 3.2 Message

```json
{
  "id": 42,
  "senderId": "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22",
  "isMine": true,
  "kind": "text",
  "body": "Chào Minh, cuối tuần này đi cà phê phố cũ không?",
  "tripInvite": null,
  "createdAt": "2026-12-19T05:20:11.000Z"
}
```

```json
{
  "id": 43,
  "senderId": "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22",
  "isMine": false,
  "kind": "trip_invite",
  "body": null,
  "tripInvite": {
    "tripId": "7a3e9c10-55b2-4d7e-9f00-3c2b1a0d9e8f",
    "tripName": "Cuối tuần Sài Gòn",
    "token": "q8Zf3k1Lw0bXv9TnR2mYc7HsD4aJ6uPe5GiKoN1tQxE"
  },
  "createdAt": "2026-12-19T05:21:30.000Z"
}
```

| Trường       | Luật                                                                                                                                                                                                                              |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`         | số nguyên 1–9007199254740991, tăng dần theo thứ tự gửi (của mọi cuộc trò chuyện, không liền nhau)                                                                                                                                |
| `senderId`   | người gửi                                                                                                                                                                                                                         |
| `isMine`     | `true` khi người gửi là người gọi                                                                                                                                                                                                 |
| `kind`       | `text` hoặc `trip_invite`. Bản sau có thể thêm loại (mục 6)                                                                                                                                                                       |
| `body`       | `text`: nội dung, 1–1000 ký tự. `trip_invite`: `null`                                                                                                                                                                             |
| `tripInvite` | `trip_invite`: `tripId` (`null` khi trip đã bị xoá), `tripName` và `token` **lúc gửi**, do database chép từ trip, không nhận từ client. Web ghép link thành `<origin>/trips/join/<token>`; trip đã xoá, link đã đổi hay hết hạn thì trang vào nhóm trả lỗi của trips.md 4.7. `text`: `null` |
| `createdAt`  | lúc gửi                                                                                                                                                                                                                           |

### 3.3 Conversation

```json
{ "user": User, "lastMessage": Message }
```

## 4. Endpoint

Thứ tự kiểm tra chung, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. `{userId}` là UUID dạng có gạch → `400 validation` với `pointer` `""`
3. `{userId}` không phải chính người gọi → `400 validation` với `pointer` `""`
4. `?before` (4.2) → `400 validation` với `pointer` `/before`
5. `Content-Type` → `415 unsupported-media-type`
6. Kích thước → `413 body-too-large`
7. JSON → `400 invalid-json`; JSON không phải object → `400 validation` với `pointer` `""`
8. Các trường → `400 validation`
9. Người gọi có dòng `profiles` (chỉ 4.3, 4.4) → `404 profile-not-found`
10. Nhắn được `{userId}` (mục 1) → `404 recipient-not-found`
11. (chỉ 4.4) người gọi là thành viên trip `tripId` → `404 trip-not-found`; link mời của trip còn hạn →
    `410 invite-expired`; trip chưa đủ 8 thành viên, trừ khi `{userId}` đã là thành viên → `409 trip-full`

| Đường dẫn                          | Việc                                   | `Allow` của `405` |
| ---------------------------------- | -------------------------------------- | ----------------- |
| `/messages`                        | các cuộc trò chuyện (4.1)              | `GET, HEAD`       |
| `/messages/{userId}`               | đọc (4.2), gửi tin (4.3)               | `GET, HEAD, POST` |
| `/messages/{userId}/trip-invite`   | mời vào nhóm (4.4)                     | `POST`            |

### 4.1 `GET /messages` — các cuộc trò chuyện của người gọi

`200`: `{ "conversations": [Conversation] }`: mỗi người đã có tin với người gọi một phần tử, tin mới nhất
(`lastMessage.id` lớn nhất) trước, tối đa 50. Không có người đang chặn hay bị người gọi chặn.

### 4.2 `GET /messages/{userId}?before=<id>` — đọc một cuộc trò chuyện

`before` (tuỳ chọn): số nguyên 1–9007199254740991, chỉ gồm chữ số; chỉ lấy tin có `id` nhỏ hơn. Tham số lạ bị
bỏ qua.

`200`: `{ "user": User, "messages": [Message], "hasMore": false }`: tối đa 50 tin mới nhất (nhỏ hơn `before`
nếu có), xếp **cũ → mới**; `hasMore` là `true` khi còn tin cũ hơn tin đầu. Chưa có tin nào: `messages` rỗng
(vd vừa bấm "Nhắn tin" từ thẻ gợi ý). Đọc trang trước: `before` = `id` của tin đầu.

### 4.3 `POST /messages/{userId}` — gửi tin

| Trường | Luật                                                                                                                                                  | `pointer` khi sai |
| ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| `body` | bắt buộc; chuỗi, bỏ khoảng trắng hai đầu còn 1–1000 ký tự (điểm mã Unicode), không chứa ký tự điều khiển nào ngoài xuống dòng (`\n`) | `/body`           |

`201`: Message vừa gửi (`kind` `text`, `isMine` `true`), `body` đã bỏ khoảng trắng hai đầu. Gửi lại là một
tin nữa.

### 4.4 `POST /messages/{userId}/trip-invite` — mời vào nhóm

| Trường   | Luật                                     | `pointer` khi sai |
| -------- | ---------------------------------------- | ----------------- |
| `tripId` | bắt buộc; chuỗi, UUID 36 ký tự có gạch   | `/tripId`         |

`201`: Message vừa gửi (`kind` `trip_invite`). Tên trip và token do database đọc từ trip lúc gửi. Mời người đã
là thành viên vẫn gửi được (trang vào nhóm trả `200`, trips.md 4.7 bước 9). Gửi lại là một tin nữa.

## 5. Không có ở bản này

Đã đọc / chưa đọc, xoá hay sửa tin, nhắn nhóm, gửi ảnh.

## 6. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, loại tin (`kind`) hay `type` lỗi. Client bỏ qua trường lạ,
không hiện tin có `kind` lạ, và xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi  |
| ----------- | --------- |
| 19 Dec 2026 | Bản đầu.  |
