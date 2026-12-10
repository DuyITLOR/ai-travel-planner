# Lịch trình đã lưu (`/itineraries`) — contract, version 1

Một **lịch trình** là lịch đi chơi một ngày ở TP.HCM mà người dùng đã bấm lưu: yêu cầu của chuyến (ngày, khung
giờ, số người, trần chi) và các điểm dừng theo giờ. Lịch có thể do Agent dựng (`source` = `agent`, lưu từ bước
"Xem lại và lưu" của tab Lịch trình) hoặc do người dùng tự xếp (`source` = `manual`); cả hai dùng chung một
tài nguyên, một bộ endpoint và một bộ luật, nên nơi nào cần lưu hay đọc một lịch đều gọi được.

Server chỉ lưu **id địa điểm, giờ, id món và số lượng**. Tên, giá, thời gian đi lại, chi phí và vi phạm luôn do
server tính lại từ dữ liệu địa điểm bằng đúng bộ luật của `docs/contract/agent.md` mục 4.5; client không gửi số
tiền nào. **Lịch còn vi phạm thì không được lưu** (`422 plan-rejected`).

Lịch là **riêng tư**: mỗi người chỉ đọc và ghi lịch của chính mình. api chạy mọi truy vấn dưới quyền của người
gọi, nên RLS trong `supabase/migrations/*_create_itineraries.sql` vẫn là lớp chặn cuối.
Test: `apps/api/tests/itineraries_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON, tên trường `camelCase`. Thời điểm là chuỗi RFC 3339 theo UTC, có mili giây, kết thúc bằng `Z`.
  `day` là `YYYY-MM-DD`, `start`/`end` là `HH:MM` 24 giờ, giờ Asia/Ho_Chi_Minh.
- **Tiền là số nguyên đồng (VND)** trong các trường kết thúc bằng `Vnd`. Server tính mọi số tiền.
- Mọi endpoint cần đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`.
- Body: `Content-Type: application/json` (không phân biệt hoa thường, được kèm tham số), tối đa 16 KiB
  (16384 byte), là một object. Trường lạ bị bỏ qua.
- `id` của lịch là UUID dạng 36 ký tự có gạch nối, chữ thường.
- Người gọi luôn là `sub` của token. Không có id người dùng trên đường dẫn hay trong body.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng hay token). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                          | When                                                                                           | Extra member                                                                                   |
| ------------------------ | ------ | ------------------------------ | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON                 | body không phải JSON hợp lệ (kể cả body rỗng)                                                  |                                                                                                |
| `validation`             | 400    | Invalid request                | body sai luật ở mục 3.2                                                                        | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer, `""` = cả body |
| `unauthenticated`        | 401    | Authentication required        | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer` |                                                                                                |
| `itinerary-not-found`    | 404    | Itinerary not found            | không có lịch với `id` này, `id` sai dạng, hoặc lịch là của người khác (cùng một body)         |                                                                                                |
| `profile-not-found`      | 404    | Profile not found              | chỉ `POST /itineraries`: tài khoản chưa có hồ sơ người dùng (dòng `profiles`) để gắn lịch      |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed             | method không có ở mục 4 cho đường dẫn đó. Kèm header `Allow`                                   |                                                                                                |
| `body-too-large`         | 413    | Request body too large         | body lớn hơn 16 KiB                                                                            |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type         | `Content-Type` thiếu hoặc không phải `application/json`                                        |                                                                                                |
| `plan-rejected`          | 422    | Plan rejected by the validator | `POST /itineraries` hoặc `PUT`: lịch còn vi phạm luật. Không có gì được lưu                    | `violations`: mảng Violation của `docs/contract/agent.md` mục 3                                |
| `internal`               | 500    | Internal error                 | mọi lỗi khác. `detail` là một câu cố định. Không có gì được lưu                                |                                                                                                |
| `database-unavailable`   | 503    | Database unavailable           | api chưa cấu hình database, hoặc không kết nối được                                            |                                                                                                |

## 3. Tài nguyên

### 3.1 Itinerary

```json
{
  "id": "0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b",
  "title": "Thứ Bảy ăn vặt Quận 1",
  "source": "manual",
  "conversationId": null,
  "origin": "227 Nguyễn Văn Cừ, Quận 5",
  "request": {
    "day": "2026-12-12",
    "start": "08:00",
    "end": "21:00",
    "people": 2,
    "budgetPerPersonVnd": 500000,
    "interests": ["street_food", "cafe"]
  },
  "stops": [
    {
      "placeId": "p001",
      "name": "Dinh Độc Lập",
      "start": "08:30",
      "end": "10:00",
      "travelMinutesFromPrevious": null,
      "items": [
        { "itemId": "p001-ticket", "name": "Vé người lớn", "unitPriceVnd": 65000, "quantity": 1 }
      ],
      "costPerPersonVnd": 65000,
      "note": "Mua vé ở cổng Nam Kỳ Khởi Nghĩa"
    }
  ],
  "cost": { "perPersonVnd": 65000, "people": 2, "totalVnd": 130000, "budgetPerPersonVnd": 500000 },
  "violations": [],
  "complete": true,
  "createdAt": "2026-12-10T05:20:11.000Z",
  "updatedAt": "2026-12-10T05:20:11.000Z"
}
```

| Trường           | Luật                                                                                                                                                    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`             | UUID, do server đặt                                                                                                                                     |
| `title`          | tên lịch, 1 tới 80 ký tự                                                                                                                                |
| `source`         | `agent` hoặc `manual`: lịch đến từ đâu. Tập mở: bản sau có thể thêm mã                                                                                  |
| `conversationId` | cuộc chat của Agent đã dựng lịch này (`docs/contract/agent.md` 4.7), hoặc `null`                                                                        |
| `origin`         | điểm xuất phát người dùng gõ, tối đa 120 ký tự, hoặc `null`. Chỉ để hiển thị, không vào luật                                                            |
| `request`        | TripRequest của `docs/contract/agent.md` mục 3. Lịch đã lưu chỉ giữ một mức tiền: `budgetPerPersonVnd` là mức đã gộp lúc lưu (mục 3.2), không có `groupBudgetVnd` hay `memberCapsVnd` |
| `stops`          | các điểm dừng theo thứ tự giờ. Mỗi phần tử là Stop của `docs/contract/agent.md` mục 3 (tên, giá, `travelMinutesFromPrevious` do server điền) kèm `note` |
| `stops[].note`   | ghi chú của người dùng cho điểm này, tối đa 200 ký tự, hoặc `null`                                                                                      |
| `cost`           | như `cost` của lịch Agent (`docs/contract/agent.md` mục 3), tính lại mỗi lần đọc                                                                        |
| `violations`     | vi phạm **tính lại lúc đọc** với dữ liệu địa điểm hiện tại. Rỗng ngay sau khi lưu; có thể khác rỗng về sau khi giờ mở cửa hay giá của địa điểm đổi      |
| `complete`       | `true` đúng khi `violations` rỗng                                                                                                                       |
| `createdAt`      | lúc tạo                                                                                                                                                 |
| `updatedAt`      | lần lưu gần nhất                                                                                                                                        |

### 3.2 ItineraryInput (body của `POST /itineraries` và `PUT /itineraries/{id}`)

```json
{
  "title": "Thứ Bảy ăn vặt Quận 1",
  "source": "manual",
  "conversationId": null,
  "origin": "227 Nguyễn Văn Cừ, Quận 5",
  "request": {
    "day": "2026-12-12",
    "start": "08:00",
    "end": "21:00",
    "people": 2,
    "budgetPerPersonVnd": 500000,
    "interests": []
  },
  "stops": [
    {
      "placeId": "p001",
      "start": "08:30",
      "end": "10:00",
      "items": [{ "itemId": "p001-ticket", "quantity": 1 }],
      "note": null
    }
  ]
}
```

| Trường            | Luật                                                                                                                  | `pointer` khi sai                              |
| ----------------- | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `title`           | bắt buộc; chuỗi, sau khi cắt khoảng trắng hai đầu còn 1 tới 80 ký tự                                                  | `/title`                                       |
| `source`          | `agent` hoặc `manual`; thiếu hay `null` là `manual`                                                                   | `/source`                                      |
| `conversationId`  | thiếu, `null`, hoặc UUID 36 ký tự. Không phải một cuộc chat của người gọi thì được lưu là `null`                      | `/conversationId`                              |
| `origin`          | thiếu, `null`, hoặc chuỗi tối đa 120 ký tự; chuỗi rỗng sau khi cắt khoảng trắng là `null`                             | `/origin`                                      |
| `request`         | bắt buộc; TripRequest với đúng luật của `docs/contract/agent.md` mục 3                                                | `/request/<trường>`                            |
| `stops`           | bắt buộc; mảng 1 tới 12 phần tử (`POST /itineraries/check` nhận từ 0)                                                 | `/stops`                                       |
| `stops[].placeId` | id địa điểm dạng `p` và ba chữ số                                                                                     | `/stops/<i>/placeId`                           |
| `stops[].start`   | `HH:MM`                                                                                                               | `/stops/<i>/start`                             |
| `stops[].end`     | `HH:MM`, sau `start`                                                                                                  | `/stops/<i>/end`                               |
| `stops[].items`   | thiếu hoặc mảng tối đa 20 phần tử `{ "itemId": chuỗi 1–80 ký tự, "quantity": số nguyên 1–20 }`. `itemId` lặp được gộp | `/stops/<i>/items`, `/stops/<i>/items/<j>/...` |
| `stops[].note`    | thiếu, `null`, hoặc chuỗi tối đa 200 ký tự; rỗng sau khi cắt khoảng trắng là `null`                                   | `/stops/<i>/note`                              |

Mọi chỗ sai được báo cùng lúc. Thứ tự các điểm trong `stops` không quan trọng: server xếp theo `start`.
Điểm không có trong dữ liệu (`unknown-place`) hay món không thuộc điểm đó (`unknown-item`) là **vi phạm**, không
phải `validation`.

**Mức tiền khi lưu.** Bộ luật chạy trên `request` đúng như client gửi, kể cả `groupBudgetVnd` và
`memberCapsVnd`. Lịch qua luật thì `budgetPerPersonVnd` được lưu là số nhỏ nhất trong: `budgetPerPersonVnd`,
các `memberCapsVnd`, và `groupBudgetVnd` chia `people` làm tròn xuống. Một lịch chung một giá cho mọi người
nên mức gộp này giữ đúng cả ba giới hạn ở những lần đọc và sửa sau.

**Luật mưa.** `rain-outdoor` (`docs/contract/agent.md` 4.5) chạy ở `check`, lúc lưu và lúc đọc như các luật
khác; ngày ngoài 7 ngày dự báo hoặc khi server không có dự báo thì luật không chạy.

### 3.3 ItineraryCheck

```json
{
  "stops": [],
  "cost": { "perPersonVnd": 0, "people": 2, "totalVnd": 0, "budgetPerPersonVnd": 500000 },
  "violations": [],
  "complete": true
}
```

`stops` (không có `note`), `cost`, `violations`, `complete` như mục 3.1.

### 3.4 ItinerarySummary

```json
{
  "id": "0b6f8a4e-1c2d-4e5f-8a9b-0c1d2e3f4a5b",
  "title": "Thứ Bảy ăn vặt Quận 1",
  "source": "manual",
  "day": "2026-12-12",
  "start": "08:00",
  "end": "21:00",
  "people": 2,
  "stopCount": 4,
  "updatedAt": "2026-12-10T05:20:11.000Z"
}
```

## 4. Endpoint

Thứ tự kiểm tra chung, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. `id` trên đường dẫn đúng dạng → `404 itinerary-not-found`
3. `Content-Type` → `415 unsupported-media-type`
4. Kích thước → `413 body-too-large`
5. JSON → `400 invalid-json`
6. Các trường → `400 validation`
7. Lịch tồn tại và là của người gọi → `404 itinerary-not-found`
8. Bộ luật (`docs/contract/agent.md` 4.5) → `422 plan-rejected`
9. Ghi; tài khoản có hồ sơ người dùng → `404 profile-not-found`

### 4.1 `POST /itineraries/check` — kiểm tra một bản nháp, không lưu

Body: `{ "request", "stops" }` theo mục 3.2 (`stops` được rỗng); các trường khác bị bỏ qua.
`200`: ItineraryCheck. Vi phạm nằm trong `violations` của response `200`, không phải lỗi: màn xếp lịch thủ
công gọi endpoint này sau mỗi lần sửa để hiện tên, giá, thời gian đi lại và luật đang vướng.

### 4.2 `POST /itineraries` — lưu một lịch mới

Body: ItineraryInput. `201`: Itinerary vừa lưu, kèm header `Location: /itineraries/<id>`.
Lịch còn vi phạm → `422 plan-rejected` kèm `violations`, không có gì được lưu.
Gửi lại cùng body tạo thêm một lịch nữa: client chỉ gửi một lần cho mỗi lần người dùng bấm lưu.

### 4.3 `GET /itineraries` — các lịch của người gọi

`200`: `{ "itineraries": ItinerarySummary[] }`, lịch sửa gần nhất trước, tối đa 50.

### 4.4 `GET /itineraries/{id}` — một lịch

`200`: Itinerary, với `cost` và `violations` tính lại lúc đọc.

### 4.5 `PUT /itineraries/{id}` — thay toàn bộ một lịch

Body: ItineraryInput (đủ như lúc tạo). `200`: Itinerary sau khi lưu. Lịch còn vi phạm → `422 plan-rejected`,
bản đã lưu giữ nguyên. Gửi lại cùng body cho cùng kết quả (chỉ `updatedAt` mới hơn).

### 4.6 `DELETE /itineraries/{id}` — xoá một lịch

`204`, không có body. Xoá rồi thì `id` đó trả `404 itinerary-not-found`.

`Allow` của `405`: `/itineraries/check` → `POST`; `/itineraries` → `GET, HEAD, POST`;
`/itineraries/{id}` → `GET, HEAD, PUT, DELETE`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, thêm mã `source`, thêm mã luật trong `violations` hay `type`
lỗi. Client bỏ qua trường lạ, hiện được mã lạ, và xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 10 Dec 2026 | Bản đầu. |
