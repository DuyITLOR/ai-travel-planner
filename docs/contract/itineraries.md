# Lịch trình đã lưu (`/itineraries`) — contract, version 1

Một **lịch trình** là lịch đi chơi ở TP.HCM mà người dùng đã bấm lưu, dài **1 tới 7 ngày liền nhau**: yêu cầu
của chuyến (ngày đầu, khung giờ mỗi ngày, số người, trần chi cho cả chuyến) và các điểm dừng theo giờ của từng ngày. Lịch có thể do Agent dựng (`source` = `agent`, lưu từ bước
"Xem lại và lưu" của tab Lịch trình) hoặc do người dùng tự xếp (`source` = `manual`); cả hai dùng chung một
tài nguyên, một bộ endpoint và một bộ luật, nên nơi nào cần lưu hay đọc một lịch đều gọi được.

Server chỉ lưu **id địa điểm, giờ, id món và số lượng**. Tên, giá, thời gian đi lại, chi phí, vi phạm và cảnh báo luôn do
server tính lại từ dữ liệu địa điểm bằng đúng bộ luật của `docs/contract/agent.md` mục 4.5; client không gửi số
tiền nào. **Lịch còn vi phạm thì không được lưu** (`422 plan-rejected`).

Lịch là **riêng tư**: mỗi người chỉ đọc và ghi lịch của chính mình, trừ khi **lưu vào một nhóm**
(`tripId`, nhóm của `docs/contract/trips.md`): khi đó mọi thành viên của nhóm đọc và sửa được lịch (4.5, mỗi
lần sửa tăng `version` để hai người sửa cùng lúc không ghi đè nhau mà không biết), còn xoá vẫn chỉ người đã lưu. Lịch chỉ tới được nhóm qua bước lưu này, tức là sau khi qua bộ luật với mức tiền của
nhóm (mục 3.2 "Lưu vào nhóm"). api chạy mọi truy vấn dưới quyền của người gọi, nên RLS trong
`supabase/migrations/*_create_itineraries.sql` và `*_itineraries_in_trips.sql` vẫn là lớp chặn cuối.
**Chỉ api ghi được lịch.** Thêm, sửa hay xoá một lịch hoặc điểm dừng của nó mà không qua api (ví dụ gọi
thẳng PostgREST bằng anon key và token của mình) bị database từ chối với `42501`, vì như vậy là lách bộ
luật: một lịch sai luật sẽ tới được nhóm. Đọc qua PostgREST vẫn theo RLS như trên.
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
| `idempotency-key-missing` | 400 | Idempotency-Key required | chỉ `POST /itineraries`: có header `Idempotency-Key` nhưng sai luật ở mục 4.2 (rỗng, dài hơn 255, ký tự ngoài ASCII in được, hay nhiều hơn một header), hoặc body có `tripId` mà không có header này (mục 4.2). Không có gì được lưu | |
| `unauthenticated`        | 401    | Authentication required        | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer` |                                                                                                |
| `itinerary-not-found`    | 404    | Itinerary not found            | không có lịch với `id` này, `id` sai dạng, hoặc lịch là của người khác (cùng một body)         |                                                                                                |
| `trip-not-found`         | 404    | Trip not found                 | `tripId` (mục 3.2) hay `{tripId}` (4.7) không phải một nhóm mà người gọi là thành viên, hoặc sai dạng (cùng một body) |                                                                                                |
| `profile-not-found`      | 404    | Profile not found              | chỉ `POST /itineraries`: tài khoản chưa có hồ sơ người dùng (dòng `profiles`) để gắn lịch      |                                                                                                |
| `method-not-allowed`     | 405    | Method not allowed             | method không có ở mục 4 cho đường dẫn đó. Kèm header `Allow`                                   |                                                                                                |
| `body-too-large`         | 413    | Request body too large         | body lớn hơn 16 KiB                                                                            |                                                                                                |
| `unsupported-media-type` | 415    | Unsupported media type         | `Content-Type` thiếu hoặc không phải `application/json`                                        |                                                                                                |
| `itinerary-conflict`     | 409    | Itinerary changed              | chỉ `PUT /itineraries/{id}`: body có `version` khác phiên bản đang lưu, tức là đã có người lưu bản khác sau khi người gọi đọc lịch (mục 4.5). Không có gì được lưu | `current`: Itinerary đang lưu (mục 3.1), đúng như người gọi đọc được ở 4.4 |
| `plan-rejected`          | 422    | Plan rejected by the validator | `POST /itineraries` hoặc `PUT`: lịch còn vi phạm luật. Không có gì được lưu                    | `violations`: mảng Violation của `docs/contract/agent.md` mục 3                                |
| `idempotency-key-reused` | 422 | Idempotency-Key reused | chỉ `POST /itineraries`: người gọi đã dùng key này để lưu một body khác. Không có gì được lưu | |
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
  "tripId": null,
  "mine": true,
  "canEdit": true,
  "version": 1,
  "updatedBy": { "userId": "6f1c2a9e-1b0d-4c8e-9f3a-2d7b5e4c1a00", "displayName": "Đạt" },
  "origin": "227 Nguyễn Văn Cừ, Quận 5",
  "request": {
    "day": "2026-12-12",
    "start": "08:00",
    "end": "21:00",
    "people": 2,
    "budgetPerPersonVnd": 500000,
    "interests": [
      "street_food",
      "cafe"
    ]
  },
  "dayCount": 1,
  "days": [
    {
      "day": "2026-12-12",
      "stops": [
        {
          "placeId": "p001",
          "name": "Dinh Độc Lập",
          "start": "08:30",
          "end": "10:00",
          "travelMinutesFromPrevious": null,
          "items": [
            {
              "itemId": "p001-ticket",
              "name": "Vé người lớn",
              "unitPriceVnd": 65000,
              "quantity": 1
            }
          ],
          "costPerPersonVnd": 65000,
          "note": "Mua vé ở cổng Nam Kỳ Khởi Nghĩa"
        }
      ],
      "cost": {
        "perPersonVnd": 65000,
        "people": 2,
        "totalVnd": 130000,
        "budgetPerPersonVnd": 500000
      },
      "violations": [],
      "warnings": []
    }
  ],
  "stops": [
    {
      "placeId": "p001",
      "name": "Dinh Độc Lập",
      "start": "08:30",
      "end": "10:00",
      "travelMinutesFromPrevious": null,
      "items": [
        {
          "itemId": "p001-ticket",
          "name": "Vé người lớn",
          "unitPriceVnd": 65000,
          "quantity": 1
        }
      ],
      "costPerPersonVnd": 65000,
      "note": "Mua vé ở cổng Nam Kỳ Khởi Nghĩa"
    }
  ],
  "cost": {
    "perPersonVnd": 65000,
    "people": 2,
    "totalVnd": 130000,
    "budgetPerPersonVnd": 500000
  },
  "violations": [],
  "warnings": [],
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
| `tripId`         | nhóm mà lịch được lưu vào (mục 3.2 "Lưu vào nhóm"), hoặc `null`                                                                                        |
| `mine`           | `true` khi người gọi là người đã lưu lịch: chỉ người đó xoá (4.6) và chuyển lịch sang nhóm khác (4.5) được                                              |
| `canEdit`        | `true` khi người gọi sửa được lịch (4.5): người đã lưu, hoặc thành viên của nhóm mà lịch được lưu vào                                                   |
| `version`        | phiên bản của lịch, số nguyên ≥ 1: `1` lúc tạo, cộng 1 mỗi lần `PUT` thành công. Gửi lại trong body của `PUT` để không ghi đè bản người khác vừa lưu (mục 4.5). Lịch lưu trước 23 Dec 2026 có `1` |
| `updatedBy`      | người lưu lần gần nhất (tạo hoặc sửa): `{ "userId", "displayName" }`, `displayName` là tên hiện tại hoặc `null`; `null` với lịch chưa sửa lần nào từ trước 23 Dec 2026. Client đọc dữ liệu cũ không có `version`, `updatedBy`, `canEdit` là `1`, `null`, `mine` |
| `origin`         | điểm xuất phát người dùng gõ, tối đa 120 ký tự, hoặc `null`. Chỉ để hiển thị, không vào luật                                                            |
| `request`        | TripRequest của `docs/contract/agent.md` mục 3. Lịch đã lưu chỉ giữ một mức tiền: `budgetPerPersonVnd` là mức đã gộp lúc lưu (mục 3.2), không có `groupBudgetVnd` hay `memberCapsVnd`. Lịch của nhóm thì khác: `people`, `groupBudgetVnd` và `memberCapsVnd` là của nhóm **lúc đọc** |
| `dayCount`       | số ngày của chuyến, 1 tới 7. Ngày thứ `i` (từ 0) là `request.day` cộng `i` ngày                                                                        |
| `days`           | `dayCount` phần tử DayView (bên dưới), theo thứ tự ngày                                                                                                 |
| `stops`          | mọi điểm dừng của mọi ngày, ngày trước rồi tới giờ. Mỗi phần tử là Stop của `docs/contract/agent.md` mục 3 (tên, giá, `travelMinutesFromPrevious` do server điền) kèm `note` |
| `stops[].note`   | ghi chú của người dùng cho điểm này, tối đa 200 ký tự, hoặc `null`                                                                                      |
| `cost`           | như `cost` của lịch Agent (`docs/contract/agent.md` mục 3) cho **cả chuyến**: `perPersonVnd` là tổng các ngày, tính lại mỗi lần đọc                      |
| `violations`     | vi phạm **tính lại lúc đọc** với dữ liệu địa điểm hiện tại, của mọi ngày và của cả chuyến. Rỗng ngay sau khi lưu; có thể khác rỗng về sau khi giờ mở cửa hay giá của địa điểm đổi, hoặc khi nhóm của lịch đổi (mục 3.2 "Lưu vào nhóm") |
| `warnings`       | cảnh báo **không chặn lưu**, tính lại lúc đọc như `violations`, của mọi ngày, theo thứ tự ngày rồi thứ tự điểm. Mỗi phần tử là RuleWarning của `docs/contract/agent.md` mục 3 (`rule`, `message`, `placeId`), kèm `day` như vi phạm của chuyến nhiều ngày (bên dưới). Mã hiện có: `rain-unchecked` (mục 3.2 "Luật mưa"), `public-holiday` (mục 3.2 "Ngày lễ"). Luôn có mặt, có thể rỗng |
| `complete`       | `true` đúng khi `violations` rỗng; `warnings` không tính                                                                                                |
| `createdAt`      | lúc tạo                                                                                                                                                 |
| `updatedAt`      | lần lưu gần nhất                                                                                                                                        |

**DayView** (phần tử của `days`):

```json
{ "day": "2026-12-12", "stops": [], "cost": { "perPersonVnd": 0, "people": 2, "totalVnd": 0, "budgetPerPersonVnd": 500000 }, "violations": [], "warnings": [] }
```

`day` là ngày `YYYY-MM-DD`; `stops` là các điểm của ngày đó như `stops` ở trên; `cost` là tiền của riêng ngày đó
(`budgetPerPersonVnd` vẫn là mức của cả chuyến); `violations` là vi phạm của riêng ngày đó, không gồm
`over-budget` và `over-group-budget` của chuyến nhiều ngày (mục 3.2); `warnings` là cảnh báo của riêng ngày đó,
không có `day`.

**Vi phạm của chuyến nhiều ngày** (`dayCount` > 1) có thêm `day` (`YYYY-MM-DD`) khi thuộc về một ngày; vi phạm
về tiền của cả chuyến không có `day`. Lịch một ngày giữ đúng Violation của `docs/contract/agent.md` mục 3.
Phần tử của `warnings` ở cấp lịch theo cùng luật: có `day` khi `dayCount` > 1, không có khi lịch một ngày.

### 3.2 ItineraryInput (body của `POST /itineraries` và `PUT /itineraries/{id}`)

```json
{
  "title": "Thứ Bảy ăn vặt Quận 1",
  "source": "manual",
  "conversationId": null,
  "tripId": null,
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
  ],
  "version": 3,
  "session": { "id": "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d", "edits": 4 }
}
```

| Trường            | Luật                                                                                                                  | `pointer` khi sai                              |
| ----------------- | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `title`           | bắt buộc; chuỗi, sau khi cắt khoảng trắng hai đầu còn 1 tới 80 ký tự                                                  | `/title`                                       |
| `source`          | `agent` hoặc `manual`; thiếu hay `null` là `manual`                                                                   | `/source`                                      |
| `conversationId`  | thiếu, `null`, hoặc UUID 36 ký tự. Không phải một cuộc chat của người gọi thì được lưu là `null`. Là cuộc chat của người gọi thì các điểm đã ghim trong cuộc đó phải có trong lịch ("Điểm đã ghim" bên dưới) | `/conversationId`                              |
| `tripId`          | thiếu, `null`, hoặc UUID 36 ký tự: lưu lịch vào nhóm này (xem "Lưu vào nhóm" bên dưới)                                | `/tripId`                                      |
| `origin`          | thiếu, `null`, hoặc chuỗi tối đa 120 ký tự; chuỗi rỗng sau khi cắt khoảng trắng là `null`                             | `/origin`                                      |
| `request`         | bắt buộc; TripRequest với đúng luật của `docs/contract/agent.md` mục 3                                                | `/request/<trường>`                            |
| `days`            | thiếu, `null`, hoặc mảng 1 tới 7 phần tử `{ "stops": [...] }`; mỗi `stops` theo đúng luật của `stops` bên dưới. Có `days` thì `stops` bị bỏ qua | `/days`, `/days/<d>/stops/<i>/...`               |
| `days[].conversationId` | thiếu, `null`, hoặc UUID 36 ký tự: cuộc chat của Agent đã dựng ngày đó. Chỉ dùng cho "Điểm đã ghim" lúc lưu, không được lưu lại | `/days/<d>/conversationId` |
| `stops`           | bắt buộc khi không có `days`, khi đó là lịch một ngày; mảng 1 tới 12 phần tử (`POST /itineraries/check` nhận từ 0)    | `/stops`                                       |
| `stops[].placeId` | id địa điểm dạng `p` và ba chữ số                                                                                     | `/stops/<i>/placeId`                           |
| `stops[].start`   | `HH:MM`                                                                                                               | `/stops/<i>/start`                             |
| `stops[].end`     | `HH:MM`, sau `start`                                                                                                  | `/stops/<i>/end`                               |
| `stops[].items`   | thiếu hoặc mảng tối đa 20 phần tử `{ "itemId": chuỗi 1–80 ký tự, "quantity": số nguyên 1–20 }`. `itemId` lặp được gộp. Lúc lưu, thiếu hay rỗng là vi phạm `no-item` ("Món ở mỗi điểm" bên dưới), không phải `validation` | `/stops/<i>/items`, `/stops/<i>/items/<j>/...` |
| `stops[].note`    | thiếu, `null`, hoặc chuỗi tối đa 200 ký tự; rỗng sau khi cắt khoảng trắng là `null`                                   | `/stops/<i>/note`                              |
| `version`         | chỉ `PUT` (`POST` bỏ qua): thiếu, `null`, hoặc số nguyên 1 tới 2⁵³−1, là `version` của lịch lúc người gọi đọc (mục 3.1). Khác phiên bản đang lưu thì `409 itinerary-conflict` (mục 4.5). Thiếu hay `null`: lịch của một nhóm → `409 itinerary-conflict` (không biết người gọi đã đọc bản nào); lịch riêng thì không so, lưu đè như trước | `/version` |
| `session`         | thiếu, `null`, hoặc `{ "id": UUID 36 ký tự, "edits": số nguyên 0 tới 10000 }`: phiên lập lịch (mục 4.8) mà lần lưu này đóng, và số lần người dùng đã sửa bản nháp trước khi bấm Lưu (web đếm). Không vào lịch, không vào so sánh `Idempotency-Key` (mục 4.2) | `/session`, `/session/id`, `/session/edits` |

Mọi chỗ sai được báo cùng lúc. Thứ tự các điểm trong `stops` không quan trọng: server xếp theo `start`.

**Phiên lập lịch** (`session`, mục 4.8). Một lần lưu thành công (`201` của 4.2 không phải lần trả lại theo key, hoặc
`200` của 4.5) với `session.id` là một phiên **đang mở của người gọi** đóng phiên đó: server ghi lúc lưu, `mode` là
`source` của lịch, id lịch, `conversationId` của lịch, `edits`, và số mili giây từ lúc mở tới lúc lưu. Id không phải
của người gọi, không có, hay phiên đã đóng thì bị bỏ qua: **lần lưu không bao giờ hỏng vì `session`**. `422
plan-rejected` với một phiên đang mở của người gọi được đếm vào phiên (số lần và số vi phạm bị chặn), như
`POST /itineraries/check` (4.1) trả vi phạm. Phiên chỉ lưu id, số đếm và thời điểm: không tên, email hay chữ người
dùng gõ.

**Chuyến nhiều ngày.** Ngày thứ `d` của `days` là `request.day` cộng `d` ngày; mọi ngày dùng chung khung giờ
`request.start`–`request.end`, số người và sở thích. Bộ luật chạy **riêng từng ngày** (giờ mở cửa, đường đi, luật
mưa của đúng ngày đó, ...). Mức tiền của `request` (`budgetPerPersonVnd`, `memberCapsVnd`, `groupBudgetVnd`) là
**cho cả chuyến**: `over-budget` và `over-group-budget` so tổng mọi ngày với mức đó, không so từng ngày. Một địa
điểm được có mặt ở nhiều ngày. `days` có đúng 1 phần tử thì như gửi `stops`.
Điểm không có trong dữ liệu (`unknown-place`) hay món không thuộc điểm đó (`unknown-item`) là **vi phạm**, không
phải `validation`.

**Mức tiền khi lưu.** Bộ luật chạy trên `request` đúng như client gửi, kể cả `groupBudgetVnd` và
`memberCapsVnd`. Lịch qua luật thì `budgetPerPersonVnd` được lưu là số nhỏ nhất trong: `budgetPerPersonVnd`,
các `memberCapsVnd`, và `groupBudgetVnd` chia `people` làm tròn xuống. Một lịch chung một giá cho mọi người
nên mức gộp này giữ đúng cả ba giới hạn ở những lần đọc và sửa sau.

**Lưu vào nhóm.** Có `tripId` thì người gọi phải là thành viên của nhóm đó, không thì `404 trip-not-found`
và không có gì được lưu (bước 7 của mục 4). `POST /itineraries` có `tripId` phải kèm header
`Idempotency-Key` (mục 4.2). Server thay ba giá trị của `request` bằng của nhóm trước khi chạy
bộ luật: `people` là số thành viên, `groupBudgetVnd` là `budgetVnd` của nhóm, `memberCapsVnd` là các cap mà
thành viên đã đặt; `budgetPerPersonVnd` client gửi vẫn là trần của riêng lịch này. Như vậy cap thấp nhất ràng
buộc mọi thành viên và tổng của cả nhóm không vượt `budgetVnd`. Lịch vi phạm thì `422 plan-rejected`: lịch
không bao giờ tới nhóm mà chưa qua bộ luật.

**Thay đổi nhóm là thay đổi lịch** (`docs/contract/trips.md` mục 3): mỗi lần đọc lịch của nhóm (4.4), bộ luật
chạy lại với số thành viên, `budgetVnd` và các cap **hiện tại** của nhóm. Có người vào nhóm, tổng ngân sách hay
một cap giảm thì lịch có thể có `over-budget` / `over-group-budget` và `complete` = `false`; một thành viên sửa
lại và lưu (4.5) để lịch qua luật lần nữa. Người đã lưu gửi `PUT` không có `tripId` thì lịch rời nhóm; thành viên
khác phải gửi đúng `tripId` đang lưu (mục 4.5).

**Ra khỏi nhóm, xoá nhóm** (`docs/contract/trips.md` mục 3, 4.8, 4.10): người đã lưu rời nhóm hay bị mời ra thì
lịch của họ trong nhóm bị xoá; xoá nhóm thì mọi lịch của nhóm bị xoá. Sau đó `GET /itineraries/{id}` của các
lịch đó trả `404 itinerary-not-found`.

**Điểm đã ghim.** Có `conversationId` là một cuộc chat của người gọi thì server đọc `pinnedIds` của tin
`selection` **gần nhất** trong cuộc đó (`docs/contract/agent.md` 4.2, 4.7), từ database, không từ body. Mỗi id
đã ghim phải là `placeId` của ít nhất một điểm dừng của lịch (ngày nào cũng được); thiếu thì là vi phạm
`pinned-missing` (`placeId` là điểm đó, không có `day`), xếp cuối `violations` theo thứ tự trong `pinnedIds`,
và lịch không được lưu (`422 plan-rejected`) ở `POST` cũng như `PUT`. Như vậy một lịch mà Agent vẫn bỏ sót điểm
ghim sau 2 vòng tự sửa không lưu được. Cuộc chat không có tin `selection`, hay `conversationId` không phải của
người gọi (được lưu là `null`), thì không có điểm ghim nào. Luật này chỉ chạy lúc lưu: `check` (4.1) và lúc đọc
(4.4) không có nó.

Chuyến nhiều ngày có một cuộc chat cho mỗi ngày: server đọc điểm ghim như trên ở **mọi** cuộc được gửi, cả
`conversationId` và từng `days[].conversationId` (một cuộc gửi nhiều lần chỉ đọc một lần), rồi gộp theo thứ tự
`conversationId`, ngày 0, ngày 1, ... (một id ghim ở nhiều cuộc chỉ tính một lần). Mỗi id đã gộp phải có trong lịch,
như trên. Cuộc không phải của người gọi không đóng góp điểm ghim nào.

**Món ở mỗi điểm.** Tiền của một điểm chỉ là các món đã chọn (vé vào cửa cũng là một món, `kind` `ticket`,
0đ khi miễn phí), nên một điểm không chọn món nào là điểm lịch không cho thấy ai chi gì ở đó. Lúc lưu (`POST`,
`PUT`), mỗi điểm dừng có `items` thiếu hay rỗng là một vi phạm `no-item` (`placeId` là điểm đó, có `day` khi
chuyến nhiều hơn một ngày), và lịch không được lưu (`422 plan-rejected`). Các vi phạm `no-item` xếp sau các luật
của `docs/contract/agent.md` 4.5 (kể cả `over-budget`, `over-group-budget`) và trước `pinned-missing`, theo thứ tự
các điểm (ngày, rồi giờ). Như `pinned-missing`, luật này chỉ chạy lúc lưu: `check` (4.1) và lúc đọc (4.4) không
có nó, nên màn xếp lịch thủ công tự báo điểm chưa chọn món và không cho bấm Lưu khi còn điểm như vậy. Lịch Agent
dựng không có điểm nào như vậy (`docs/contract/agent.md` 4.5 "Món ở mỗi điểm").

**Lịch không có cuộc chat.** Điểm ghim là một phần của cuộc chat với Agent (xác nhận 1 của
`docs/contract/agent.md` 4.2), nên lịch không gửi cuộc chat nào (`conversationId` và mọi `days[].conversationId`
thiếu hay `null`, ví dụ lịch người dùng tự lập, `source` `manual`) theo định nghĩa không có điểm ghim, và được lưu
nếu qua bộ luật. Bỏ `conversationId` của một lịch Agent dựng không làm lịch đó lọt qua luật nào khác: mọi luật của
mục 4 bước 8 vẫn chạy trên đúng các điểm dừng được gửi.

**Ngày lễ.** Ngày nào của chuyến là ngày lễ toàn quốc của Việt Nam (Nager.Date, như `holiday` của
`docs/contract/weather.md`, với **mọi** ngày trong năm, không chỉ 14 ngày dự báo) thì ngày đó có một cảnh báo
`public-holiday` trong `warnings`, không có `placeId`, đứng sau các cảnh báo của các điểm trong ngày: "Ngày dd/mm là
ngày lễ (<tên>): nhiều nơi đông hơn, giờ mở có thể khác." Không chặn lưu, không đổi `complete`. Chạy ở `check`, lúc
lưu và lúc đọc; không lấy được danh sách ngày lễ của năm đó thì không có cảnh báo này.

**Luật mưa.** `rain-outdoor` (`docs/contract/agent.md` 4.5) chạy ở `check`, lúc lưu và lúc đọc như các luật
khác. Ngày ngoài 7 ngày dự báo, hoặc khi server không có dự báo (nguồn thời tiết lỗi), luật không chạy được cho
ngày đó: không có vi phạm, lịch vẫn lưu được và `complete` không đổi, nhưng **mỗi điểm ngoài trời**
(`indoor_outdoor` = `outdoor`) của ngày đó có một cảnh báo `rain-unchecked` trong `warnings` (`placeId` là điểm
đó), để không điểm nào hiện như đã kiểm tra mưa khi chưa kiểm tra. Điểm trong nhà, hay ngày có dự báo, không có
cảnh báo này. Lần đọc sau, khi ngày đã vào 7 ngày dự báo, luật chạy và cảnh báo mất.

### 3.3 ItineraryCheck

```json
{
  "dayCount": 1,
  "days": [
    {
      "day": "2026-12-12",
      "stops": [],
      "cost": { "perPersonVnd": 0, "people": 2, "totalVnd": 0, "budgetPerPersonVnd": 500000 },
      "violations": [],
      "warnings": []
    }
  ],
  "stops": [],
  "cost": { "perPersonVnd": 0, "people": 2, "totalVnd": 0, "budgetPerPersonVnd": 500000 },
  "violations": [],
  "warnings": [],
  "complete": true
}
```

`dayCount`, `days`, `stops` (không có `note`), `cost`, `violations`, `warnings`, `complete` như mục 3.1. Ngày không có điểm
nào vẫn có mặt trong `days`, với `stops` rỗng.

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
  "dayCount": 1,
  "stopCount": 4,
  "tripId": null,
  "updatedAt": "2026-12-10T05:20:11.000Z"
}
```

## 4. Endpoint

Thứ tự kiểm tra chung, mỗi endpoint chỉ dùng các bước nó có:

1. Đăng nhập → `401 unauthenticated`
2. `id` trên đường dẫn đúng dạng → `404 itinerary-not-found`; chỉ 4.2: header `Idempotency-Key`, nếu có, đúng
   luật → `400 idempotency-key-missing`
3. `Content-Type` → `415 unsupported-media-type`
4. Kích thước → `413 body-too-large`
5. JSON → `400 invalid-json`
6. Các trường → `400 validation`; chỉ 4.2, sau đó: body có `tripId` (khác `null`) mà không có header
   `Idempotency-Key` → `400 idempotency-key-missing`. Bước này chỉ xem request, chưa đụng tới nhóm hay
   lịch đã lưu.
7. Lịch tồn tại và người gọi đọc được nó (4.4) → `404 itinerary-not-found`; chỉ 4.5, sau đó: người gọi không phải
   người đã lưu mà `tripId` của body khác `tripId` đang lưu → `400 validation` (`pointer` `/tripId`); `tripId` là
   nhóm của người gọi → `404 trip-not-found`. Chỉ 4.2, sau đó: key đã dùng thì trả lại lịch đã lưu, hoặc
   `422 idempotency-key-reused` (mục 4.2). Kiểm tra nhóm đi **trước**: người đã rời nhóm không nhận lại
   được lịch lưu vào nhóm đó.
8. Bộ luật (`docs/contract/agent.md` 4.5); chỉ 4.2 và 4.5: cả điểm không có món (`no-item`, mục 3.2 "Món ở mỗi
   điểm") và điểm đã ghim của cuộc chat (mục 3.2 "Điểm đã ghim") → `422 plan-rejected`
   8a. Chỉ 4.5: body có `version` khác phiên bản đang lưu → `409 itinerary-conflict`. Phép so nằm **trong cùng lệnh
   ghi** của bước 9, nên hai lần lưu cùng một `version` không bao giờ cùng thành công
9. Ghi; tài khoản có hồ sơ người dùng → `404 profile-not-found`

### 4.1 `POST /itineraries/check` — kiểm tra một bản nháp, không lưu

Body: `{ "request", "days" }` hoặc `{ "request", "stops" }` theo mục 3.2 (mỗi `stops` được rỗng), và `session` tuỳ chọn
(`{ "id" }` như mục 3.2; `edits` bị bỏ qua); các trường khác bị bỏ qua. Kết quả có vi phạm và `session.id` là phiên đang
mở của người gọi thì phiên đếm thêm một lần kiểm tra có vi phạm và số vi phạm đó (mục 3.2 "Phiên lập lịch").
`200`: ItineraryCheck. Vi phạm nằm trong `violations` (cảnh báo trong `warnings`) của response `200`, không phải lỗi: màn xếp lịch thủ
công gọi endpoint này sau mỗi lần sửa để hiện tên, giá, thời gian đi lại và luật đang vướng.

### 4.2 `POST /itineraries` — lưu một lịch mới

Body: ItineraryInput. `201`: Itinerary vừa lưu, kèm header `Location: /itineraries/<id>`.
Lịch còn vi phạm → `422 plan-rejected` kèm `violations`, không có gì được lưu.

Header `Idempotency-Key` (**bắt buộc khi body có `tripId`**, tuỳ chọn cho lịch riêng; web luôn gửi): đúng một header, 1–255 ký tự ASCII in được (`0x20`–`0x7E`)
sau khi bỏ khoảng trắng hai đầu, do client chọn, **một key cho mỗi body**: bấm Lưu lại với đúng body đó dùng lại key
cũ, sửa lịch thì key mới. Key thuộc về người gọi: hai người dùng cùng một key không ảnh hưởng nhau.

- Key chưa dùng: lưu như thường, key được giữ cùng lịch.
- Key đã dùng với **cùng body** (so JSON, không kể thứ tự trường, không kể `session`): không lưu thêm, không đóng phiên nào. Trả `201` với lịch đã lưu lần
  trước (cùng `id`, `Location`; vi phạm tính lại với nhóm hiện tại như mọi lần đọc) và header `Idempotent-Replayed: true`.
- Key đã dùng với **body khác** → `422 idempotency-key-reused`, không có gì được lưu.
- Lịch đã xoá thì key của nó được dùng lại như key mới.

Không gửi key, với lịch riêng (không có `tripId`, hoặc `tripId` = `null`): mỗi request tạo một lịch.
Có `tripId` mà không gửi key → `400 idempotency-key-missing` (bước 6 của mục 4), không có gì được lưu: gửi
cùng một lần lưu vào nhóm hai lần không bao giờ thành hai lịch trong nhóm.

### 4.3 `GET /itineraries` — các lịch của người gọi

`200`: `{ "itineraries": ItinerarySummary[] }`, lịch sửa gần nhất trước, tối đa 50.

### 4.4 `GET /itineraries/{id}` — một lịch

`200`: Itinerary, với `cost` và `violations` tính lại lúc đọc. Đọc được lịch của chính mình, và lịch đã lưu vào
một nhóm mà người gọi là thành viên (`mine` = `false`). Mọi lịch khác: `404 itinerary-not-found`.

### 4.5 `PUT /itineraries/{id}` — thay toàn bộ một lịch

Body: ItineraryInput (đủ như lúc tạo), nên gửi kèm `version` đã đọc. `200`: Itinerary sau khi lưu, `version` tăng 1,
`updatedBy` là người gọi. Lịch còn vi phạm → `422 plan-rejected`, bản đã lưu giữ nguyên. Gửi lại cùng body không có
`version` cho cùng kết quả (chỉ `updatedAt`, `version` mới hơn).

**Ai sửa được.** Người đã lưu, và mọi thành viên của nhóm mà lịch được lưu vào (`canEdit`, mục 3.1). Người ngoài
nhận `404 itinerary-not-found`, như khi đọc. Thành viên không phải người đã lưu:

- phải gửi đúng `tripId` đang lưu, không thì `400 validation` (`pointer` `/tripId`): chỉ người đã lưu chuyển lịch
  sang nhóm khác hay ra khỏi nhóm;
- không đổi người đã lưu (`mine`) hay cuộc chat của lịch: `conversationId` của body bị bỏ qua, lịch giữ
  `conversationId` đang lưu, và điểm đã ghim (mục 3.2 "Điểm đã ghim") là của cuộc chat đó, đọc như người đã lưu đọc.

**Sửa cùng lúc.** Mỗi lần `PUT` thành công tăng `version`. Body có `version` mà khác phiên bản đang lưu (một thành
viên khác vừa lưu) → `409 itinerary-conflict` kèm `current` là lịch đang lưu, không có gì được ghi: client giữ bản
người dùng đang sửa, cho biết ai đã lưu (`current.updatedBy`) và để người dùng chọn xem bản mới hay lưu lại với
`version` của `current` (ghi đè có biết). Không gửi `version`: lịch đang lưu vào một nhóm cũng là `409
itinerary-conflict` kèm `current`, vì server không biết người gọi đã đọc bản nào và hai thành viên không bao giờ
đè nhau mà không biết; lịch riêng (chỉ người đã lưu sửa) thì không so (client cũ).

### 4.6 `DELETE /itineraries/{id}` — xoá một lịch

`204`, không có body. Xoá rồi thì `id` đó trả `404 itinerary-not-found`. Chỉ người đã lưu: thành viên khác của nhóm
nhận `404 itinerary-not-found`, như người ngoài.

### 4.7 `GET /trips/{tripId}/itineraries` — các lịch đã lưu vào một nhóm

`200`: `{ "itineraries": ItinerarySummary[] }`, mọi lịch mà thành viên đã lưu vào nhóm, sửa gần nhất trước,
tối đa 50. Người gọi không phải thành viên, nhóm không có, hoặc `{tripId}` sai dạng → `404 trip-not-found`.

### 4.8 `POST /plan-sessions` — mở một phiên lập lịch

Một phiên đo một lần lập lịch từ lúc người dùng mở màn tạo lịch tới lúc bấm Lưu (mục 3.2 "Phiên lập lịch"): web gọi
endpoint này một lần khi mở trang `/itinerary` để tạo lịch mới, rồi gửi `session` khi kiểm tra (4.1) và khi lưu
(4.2, 4.5). Admin đọc các phiên ở `docs/contract/admin.md` 5.17.

Body: `{ "mode": "agent" | "manual" | null }` (`mode` thiếu là `null`: chưa chọn cách lập; lúc đóng, `mode` là `source`
của lịch đã lưu), `pointer` `/mode` khi sai. Các bước 1, 3–6 và 9 của mục 4. `201`:

```json
{ "id": "9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d", "openedAt": "2026-12-23T09:00:00.123Z" }
```

`openedAt` là giờ server. Server ghi một dòng log JSON cho mỗi việc của phiên, chỉ id và số: `plan session opened`
(`session_id`), `plan session check` (`session_id`, `violations`), `plan session rejected` (`session_id`, `violations`),
`plan session saved` (`session_id`, `mode`, `elapsed_ms`, `edits`, `violations_blocked`, `itinerary_id`,
`conversation_id`).

`Allow` của `405`: `/itineraries/check` → `POST`; `/itineraries` → `GET, HEAD, POST`;
`/itineraries/{id}` → `GET, HEAD, PUT, DELETE`; `/trips/{tripId}/itineraries` → `GET, HEAD`; `/plan-sessions` → `POST`.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào các tài nguyên, thêm mã `source`, thêm mã luật trong `violations` hay `type`
lỗi. Client bỏ qua trường lạ, hiện được mã lạ, và xử lý `type` lạ theo `status`.

| Ngày        | Thay đổi |
| ----------- | -------- |
| 10 Dec 2026 | Bản đầu. |
| 10 Dec 2026 | Thêm chuyến nhiều ngày (1–7): `days` trong ItineraryInput, `dayCount`, `days` trong Itinerary và ItineraryCheck, `dayCount` trong ItinerarySummary, `day` của vi phạm. Mức tiền của `request` là cho cả chuyến. Lịch một ngày không đổi. |
| 11 Dec 2026 | Lưu vào nhóm: `tripId` trong ItineraryInput, `tripId` và `mine` trong Itinerary, `tripId` trong ItinerarySummary, `GET /trips/{tripId}/itineraries` (4.7), lỗi `trip-not-found`. Bộ luật dùng mức tiền của nhóm lúc lưu và lúc đọc. |
| 13 Dec 2026 | Chỉ api ghi được lịch và điểm dừng; ghi thẳng qua PostgREST bị từ chối (`42501`). |
| 13 Dec 2026 | `Idempotency-Key` cho `POST /itineraries`: bấm Lưu hai lần hay gửi lại request chỉ tạo một lịch; lỗi `idempotency-key-missing`, `idempotency-key-reused`. |
| 13 Dec 2026 | Thêm `warnings` (RuleWarning của `docs/contract/agent.md` mục 3, không chặn lưu, không tính vào `complete`) trong Itinerary, ItineraryCheck và DayView. Ngày không có dự báo: mỗi điểm ngoài trời có cảnh báo `rain-unchecked` thay vì luật mưa lặng lẽ không chạy (mục 3.2 "Luật mưa"). Client đọc dữ liệu cũ không có `warnings` là `[]`. |
| 13 Dec 2026 | `POST /itineraries` có `tripId` thì bắt buộc `Idempotency-Key`; thiếu → `400 idempotency-key-missing` (bước 6 của mục 4). Lịch riêng không đổi: key vẫn tuỳ chọn. |
| 15 Dec 2026 | Lưu (`POST`, `PUT`) kiểm tra điểm đã ghim: `conversationId` là cuộc chat của người gọi thì mọi id trong `pinnedIds` của tin `selection` gần nhất phải có trong lịch, thiếu là vi phạm `pinned-missing` và `422 plan-rejected` (mục 3.2 "Điểm đã ghim"). Body không đổi. |
| 15 Dec 2026 | Thêm `days[].conversationId` (tuỳ chọn, không lưu): lưu chuyến nhiều ngày kiểm tra điểm ghim của cuộc chat của **mọi** ngày, không chỉ ngày đầu. Lịch không có cuộc chat nào không có điểm ghim (mục 3.2 "Lịch không có cuộc chat"). Không breaking: trường tuỳ chọn mới. |
| 15 Dec 2026 | Lưu (`POST`, `PUT`) từ chối điểm dừng không có món: `items` thiếu hay rỗng là vi phạm `no-item` và `422 plan-rejected` (mục 3.2 "Món ở mỗi điểm"), như bộ chấm `eval/eval.mjs` đếm `NO_ITEM`. Trước đây điểm đó được lưu với tiền 0. Siết luật, làm tại chỗ trước khi phát hành (chỉ web của repo này là client); `check` và lúc đọc không đổi. |
| 16 Dec 2026 | Rời nhóm, bị mời ra hay xoá nhóm (`docs/contract/trips.md` 4.8, 4.10) xoá lịch trong nhóm: của người ra, hoặc của cả nhóm. Trước đây xoá nhóm chỉ làm lịch rời nhóm (`tripId` = `null`). |
| 23 Dec 2026 | Sửa cùng nhau: mọi thành viên của nhóm `PUT` được lịch của nhóm (trước đây chỉ người đã lưu, thành viên nhận `404`); thành viên không đổi `tripId`, người đã lưu hay cuộc chat. Thêm `version`, `updatedBy`, `canEdit` trong Itinerary, `version` trong body của `PUT` và lỗi `409 itinerary-conflict` (problem type mới) kèm `current`. Thêm cảnh báo `public-holiday` (mục 3.2 "Ngày lễ"), `session` trong body (mục 3.2 "Phiên lập lịch") và `POST /plan-sessions` (4.8). Không breaking cho client cũ: trường mới, `version` tuỳ chọn. `DELETE` không đổi. |
| 24 Dec 2026 | 4.5: `PUT` lịch của một nhóm không có `version` → `409 itinerary-conflict` kèm `current` (trước đây lưu đè không so), để hai thành viên không bao giờ đè nhau mà không biết. Web của repo này luôn gửi `version`; lịch riêng không đổi. |
