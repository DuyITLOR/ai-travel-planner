# Bài đăng (`/posts`, `/comments`, `/me`) — contract, version 1

Bảng tin cộng đồng (F7): đọc bảng tin, đăng bài, thích, bình luận, xoá. Web gọi các endpoint này;
api chạy mọi truy vấn **dưới quyền của người gọi** (vai trò `authenticated` hoặc `anon` của Postgres,
kèm `sub` của token), nên RLS và quyền cột trong `supabase/migrations/*_posts*.sql` vẫn là lớp chặn cuối.
Test: `apps/api/tests/posts_contract.rs` đọc bảng lỗi ở mục 2 của file này.

Bài quảng bá phải được admin duyệt mới hiện với người khác (`docs/contract/admin.md` mục 5.3). Bài khoảnh khắc
không cần duyệt. Bài chưa duyệt hay bị từ chối chỉ tác giả thấy; với người khác nó như không tồn tại.

## 1. Quy ước

- JSON, tên trường `camelCase`. Mọi thời điểm là chuỗi RFC 3339 theo UTC, có micro giây, kết thúc bằng `Z`
  (vd `2026-12-01T07:32:05.123456Z`).
- Đăng nhập: `Authorization: Bearer <access token của Supabase Auth>` (ES256/RS256 theo khoá công khai
  của project, hoặc HS256 theo JWT secret cũ). Endpoint ghi "khách được" chạy không cần header; **có header
  mà token sai hay hết hạn thì vẫn là `401`**, không bị coi là khách.
- Body của request (nếu có): `Content-Type: application/json`, tối đa 16 KiB (16384 byte), là một object.
- Id trên đường dẫn là UUID dạng 36 ký tự có gạch nối. Dạng khác là `404` của tài nguyên đó.
- Ảnh không đi qua api: trình duyệt tải thẳng lên Supabase Storage vào thư mục `<id người dùng>/`, rồi gửi
  đường dẫn. Ảnh bài đăng ở bucket `post-images` (gửi trong `imagePaths`), ảnh đại diện ở bucket `avatars`
  (gửi trong `avatarPath`). Cả hai bucket đều public: URL ảnh là
  `<SUPABASE_URL>/storage/v1/object/public/<bucket>/<đường dẫn>`.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                    | When                                                                                                                 | Extra member                                                                                                         |
| ------------------------ | ------ | ------------------------ | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON           | body không phải JSON hợp lệ (kể cả body rỗng)                                                                        |                                                                                                                      |
| `validation`             | 400    | Invalid request          | body hoặc query sai luật ở mục 4                                                                                     | `errors`: mỗi trường sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer vào body, hoặc `?<tên>` cho query |
| `unauthenticated`        | 401    | Authentication required  | thiếu token ở endpoint cần đăng nhập, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer` |                                                                                                                      |
| `not-verified-business`  | 403    | Not a verified business  | đăng bài `promo` khi hồ sơ chưa có `isVerifiedBusiness`                                                              |                                                                                                                      |
| `not-post-author`        | 403    | Not the post's author    | xoá bài của người khác                                                                                               |                                                                                                                      |
| `not-comment-author`     | 403    | Not the comment's author | xoá bình luận của người khác                                                                                         |                                                                                                                      |
| `post-not-found`         | 404    | Post not found           | không có bài với id đó, hoặc id không phải UUID                                                                      |                                                                                                                      |
| `comment-not-found`      | 404    | Comment not found        | không có bình luận với id đó, hoặc id không phải UUID                                                                |                                                                                                                      |
| `profile-not-found`      | 404    | Profile not found        | `GET /me`, `PATCH /me` khi tài khoản chưa có hồ sơ                                                                   |                                                                                                                      |
| `method-not-allowed`     | 405    | Method not allowed       | method mà đường dẫn không nhận. Kèm header `Allow`                                                                   |                                                                                                                      |
| `body-too-large`         | 413    | Request body too large   | body lớn hơn 16 KiB                                                                                                  |                                                                                                                      |
| `unsupported-media-type` | 415    | Unsupported media type   | endpoint có body mà `Content-Type` thiếu hoặc không phải `application/json`                                          |                                                                                                                      |
| `internal`               | 500    | Internal error           | mọi lỗi khác. `detail` là một câu cố định                                                                            |                                                                                                                      |
| `database-unavailable`   | 503    | Database unavailable     | api chưa cấu hình database, hoặc không kết nối được                                                                  |                                                                                                                      |

Thứ tự kiểm tra của endpoint có body: đăng nhập → `Content-Type` → kích thước → JSON → các trường →
id trên đường dẫn và sự tồn tại → quyền. Endpoint không body: đăng nhập → id → tồn tại → quyền.

## 3. Tài nguyên

### Post

```json
{
  "id": "3f0c…",
  "kind": "moment",
  "status": "approved",
  "reviewNote": null,
  "body": "Cà phê sáng ở quận 1",
  "imagePaths": ["6f1c…/2222….jpg", "6f1c…/3333….png"],
  "imagePath": "6f1c…/2222….jpg",
  "createdAt": "2026-12-01T07:32:05.123456Z",
  "author": { "id": "6f1c…", "displayName": "Linh", "avatarPath": "6f1c…/4444….jpg", "isVerifiedBusiness": false },
  "place": { "id": "p001", "name": "Chợ Bến Thành" },
  "journey": {
    "stops": [
      { "id": "p001", "name": "Chợ Bến Thành", "district": "Quận 1", "lat": 10.7725, "lon": 106.698 },
      { "id": "p020", "name": "Landmark 81", "district": "Bình Thạnh", "lat": 10.7951, "lon": 106.7218 }
    ]
  },
  "likeCount": 3,
  "likedByMe": true,
  "comments": [Comment]
}
```

| Trường       | Luật                                                                                  |
| ------------ | ------------------------------------------------------------------------------------- |
| `kind`       | `"moment"` (khoảnh khắc) hoặc `"promo"` (quảng bá, chỉ doanh nghiệp đã duyệt)         |
| `status`     | `"approved"` (hiện với mọi người), `"pending"` (bài quảng bá chờ admin duyệt) hoặc `"rejected"` (admin từ chối). Bài khoảnh khắc luôn `"approved"`. Người khác chỉ thấy bài `"approved"` |
| `reviewNote` | lý do admin từ chối, chỉ khi `status` là `"rejected"` và người gọi là tác giả; còn lại `null` |
| `imagePaths` | 0–4 đường dẫn trong bucket `post-images`, theo thứ tự lúc đăng                        |
| `imagePath`  | cũ, giữ cho client bản trước: phần tử đầu của `imagePaths`, hoặc `null` khi không có ảnh |
| `author`     | Author (xem dưới)                                                                     |
| `place`      | `null` khi không gắn địa điểm (hoặc địa điểm đã bị xoá)                               |
| `journey`    | `null`, hoặc hành trình tác giả chia sẻ từ sổ địa điểm: `stops` là các nơi theo thứ tự tác giả gửi. Địa điểm đã bị xoá khỏi hệ thống không có trong `stops`; còn dưới 2 nơi thì `journey` là `null`. **Không** kèm ngày giờ hay ghi chú check-in: sổ địa điểm là riêng tư (`docs/contract/notebook.md`) |
| `likeCount`  | số nguyên ≥ 0                                                                         |
| `likedByMe`  | người gọi đã thích chưa; khách luôn là `false`                                        |
| `comments`   | mọi bình luận của bài, cũ trước mới sau                                               |

### Comment

```json
{
  "id": "9a1b…",
  "postId": "3f0c…",
  "body": "Đẹp quá",
  "createdAt": "2026-12-01T08:00:00.000000Z",
  "author": { "id": "0b7e…", "displayName": "Minh", "avatarPath": null, "isVerifiedBusiness": false }
}
```

### Author

`{ "id": "6f1c…", "displayName": "Linh", "avatarPath": "6f1c…/4444….jpg", "isVerifiedBusiness": false }`

| Trường        | Luật                                                                  |
| ------------- | --------------------------------------------------------------------- |
| `displayName` | tên hiển thị hiện tại của người đó (đổi tên thì mọi bài cũ đổi theo)  |
| `avatarPath`  | `null` hoặc đường dẫn trong bucket `avatars`                          |

### Profile

Author cộng thêm `bio`, `isAdmin` và `isObserver`: `{ "id": "6f1c…", "displayName": "Linh", "bio": "Mê cà phê sáng.",
"avatarPath": null, "isVerifiedBusiness": false, "isAdmin": false, "isObserver": false }`. `bio` là `null` hoặc chuỗi
1–160 ký tự, có thể có xuống dòng. `isAdmin`: người này dùng được `/admin/*` (`docs/contract/admin.md`); chỉ đặt được
bằng SQL. `isObserver`: người này đọc được các trang quan sát (`docs/contract/admin.md` 5.13–5.18), chỉ đọc; chỉ đặt
được bằng SQL, độc lập với `isAdmin` (admin không có cờ này vẫn là `false`). api luôn gửi cả hai; client đọc một
`isObserver` thiếu (api bản trước) là `false`.

## 4. Endpoint

### 4.1 `GET /posts` — bảng tin (khách được)

| Query    | Luật                                                                                                               |
| -------- | ------------------------------------------------------------------------------------------------------------------ |
| `filter` | `all` (mặc định), `photos` (có ảnh), `promo` (quảng bá), `mine` (bài của người gọi, mọi `status`; **khách gọi là `401`**) |
| `before` | `createdAt` của bài cuối trang trước, RFC 3339 có múi giờ. Chỉ trả bài **cũ hơn** thời điểm này                    |
| `limit`  | số nguyên 1–50, mặc định 20                                                                                        |

Giá trị sai luật là `400 validation` (`pointer` = `?filter`, `?before`, `?limit`). Tham số khác bị bỏ qua.

Trừ `mine`, chỉ có bài `status` `"approved"`.
`200`: `{ "posts": [Post], "nextBefore": string | null }`. Bài mới trước. `nextBefore` là `createdAt` của
bài cuối trang khi còn bài cũ hơn, `null` khi hết.

### 4.2 `POST /posts` — đăng bài (cần đăng nhập)

| Trường      | Luật                                                                                                                  |
| ----------- | --------------------------------------------------------------------------------------------------------------------- |
| `body`      | bắt buộc, chuỗi; sau khi bỏ khoảng trắng hai đầu dài 1–2000 ký tự. Lưu bản đã bỏ khoảng trắng                         |
| `kind`      | `"moment"` (mặc định khi thiếu hoặc `null`) hoặc `"promo"`                                                            |
| `placeId`   | `null` (mặc định) hoặc id địa điểm có thật: `p` và 3 chữ số. Không có địa điểm đó: `validation` ở `/placeId`          |
| `imagePaths` | mảng (mặc định rỗng) tối đa 4 đường dẫn khác nhau, mỗi cái là `<id người gọi>/<UUID>.<jpg\|png\|webp>`, chữ thường. Hơn 4 hay trùng: `validation` ở `/imagePaths`; một đường dẫn sai dạng hay thư mục người khác: `validation` ở `/imagePaths/<vị trí>` |
| `imagePath`  | cũ: `null` (mặc định) hoặc một đường dẫn cùng luật, coi như `imagePaths` một phần tử. Gửi cả hai mà cùng khác rỗng: `validation` ở `/imagePath` |
| `journeyPlaceIds` | `null`, thiếu hoặc mảng rỗng: bài không kèm hành trình. Ngược lại là 2–200 id địa điểm khác nhau, theo thứ tự đi. Không phải mảng, sai số lượng hay trùng: `validation` ở `/journeyPlaceIds`; một phần tử sai dạng id: `validation` ở `/journeyPlaceIds/<vị trí>`; có nơi người gọi chưa check-in (kể cả id không tồn tại): `validation` ở `/journeyPlaceIds` |

Trường khác bị bỏ qua (kể cả `id`, `authorId`, `createdAt`: server đặt). `kind: "promo"` khi chưa là doanh nghiệp
đã duyệt: `403 not-verified-business`. `201`: Post vừa tạo (`likeCount` 0, `comments` rỗng). Bài `promo` có
`status` `"pending"` và chỉ tác giả thấy tới khi admin duyệt; bài `moment` có `status` `"approved"`. Gửi `status` bị bỏ qua.

### 4.3 `DELETE /posts/{postId}` — xoá bài (cần đăng nhập)

`200`: `{ "imagePaths": [string], "imagePath": string | null }`, đường dẫn ảnh của bài để client xoá khỏi
Storage (`imagePath` như ở Post). Bình luận và lượt thích bị xoá theo. Bài của người khác: `403 not-post-author`;
bài chưa duyệt hay bị từ chối của người khác: `404 post-not-found` (mục 4.10). Tác giả xoá được bài của mình ở mọi `status`.

### 4.4 `PUT /posts/{postId}/like`, `DELETE /posts/{postId}/like` — thích, bỏ thích (cần đăng nhập)

`204`, không body. Lặp lại không đổi gì: thích bài đã thích, hay bỏ thích bài chưa thích, vẫn là `204`.

### 4.5 `POST /posts/{postId}/comments` — bình luận (cần đăng nhập)

Body `{ "body": string }`: sau khi bỏ khoảng trắng hai đầu dài 1–500 ký tự. `201`: Comment vừa tạo.

### 4.6 `DELETE /comments/{commentId}` — xoá bình luận (cần đăng nhập)

`204`. Bình luận của người khác: `403 not-comment-author`.

### 4.7 `GET /posts/mentioned-places` — địa điểm được nhắc nhiều (khách được)

Query `limit`: 1–20, mặc định 5. Đếm trong 200 bài `"approved"` gần nhất có gắn địa điểm.
`200`: `{ "places": [{ "id", "name", "category", "district", "count" }] }`, `count` giảm dần, bằng nhau thì theo `id`.

### 4.8 `GET /me` — hồ sơ của người gọi (cần đăng nhập)

`200`: Profile.

### 4.9 `PATCH /me` — sửa hồ sơ của người gọi (cần đăng nhập)

Body là object; trường nào thiếu thì giữ nguyên, object rỗng không đổi gì. Trường khác bị bỏ qua
(kể cả `id`, `isVerifiedBusiness`).

| Trường        | Luật                                                                                                         |
| ------------- | ------------------------------------------------------------------------------------------------------------ |
| `displayName` | chuỗi; sau khi bỏ khoảng trắng hai đầu dài 1–40 ký tự. Lưu bản đã bỏ khoảng trắng. `null` là `validation`   |
| `bio`         | `null` hoặc chuỗi; bỏ khoảng trắng hai đầu, tối đa 160 ký tự. Chuỗi rỗng sau khi bỏ khoảng trắng lưu là `null` |
| `avatarPath`  | `null` (gỡ ảnh) hoặc `<id người gọi>/<UUID>.<jpg\|png\|webp>`, chữ thường, trong bucket `avatars`. Thư mục người khác là `validation` |

`200`: Profile sau khi sửa. Chưa có hồ sơ: `404 profile-not-found`. Method khác `GET`, `HEAD`, `PATCH` trên `/me`:
`405`, `Allow: GET, HEAD, PATCH`. Ảnh cũ không bị xoá khỏi Storage; client tự xoá sau khi `PATCH` thành công.

### 4.10 Bài chưa duyệt

Với người không phải tác giả, bài `status` khác `"approved"` không tồn tại: 4.3, 4.4 và 4.5 trên bài đó trả
`404 post-not-found`, giống bài không có. Tác giả thích, bình luận và xoá được bài của mình ở mọi `status`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào response, thêm `type` lỗi hay giá trị `filter`; client bỏ qua trường lạ và xử lý
`type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 22 Dec 2026 | F9: bài quảng bá chờ admin duyệt. Post thêm `status`, `reviewNote`; Profile thêm `isAdmin`; bảng tin, 4.7 chỉ đếm bài `"approved"`; mục 4.10. |
| 24 Dec 2026 | Profile thêm `isObserver` (quyền chỉ đọc các trang quan sát, `docs/contract/admin.md` 5.13–5.18). Không breaking: trường mới. |
| 30 Dec 2026 | Chia sẻ hành trình: Post thêm `journey`, `POST /posts` nhận `journeyPlaceIds`. Không breaking: trường mới, không bắt buộc. |
