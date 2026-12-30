# Agent lập lịch (`/agent/suggest`, `/agent/schedule`, `/agent/conversations`) — contract, version 1

Tính năng LLM của dự án (proposal mục 2, F5): người dùng mô tả chuyến đi bằng lời, Agent đề xuất
điểm đến, người dùng bỏ hoặc ghim (xác nhận 1), Agent xếp lịch một ngày kèm món và tiền, code kiểm
tra lịch, người dùng xem lại (xác nhận 2). Version 1 là lát mỏng: một ngày, một mức chi mỗi người,
chưa có nhóm, sở thích đã lưu hay thời tiết. Server lưu **lịch sử chat** của từng tài khoản (mục 4.6,
4.7; bảng `agent_conversations`, `agent_messages`), nhưng chưa lưu lịch thành chuyến đi.

Model không đọc database và không tự tính tiền. Nó chỉ gọi các tool của mục 4.4; tên, giá và mọi số
tiền trong response do server điền từ dữ liệu 150 điểm (`places`, `menu_items`, `travel_times`).
Test: `apps/api/tests/agent_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON UTF-8, tên trường `camelCase`. Server bỏ qua trường lạ trong request; client bỏ qua trường lạ
  trong response.
- **Tiền là số nguyên đồng (VND)**, trong trường kết thúc bằng `Vnd`, từ 0 tới 2⁵³−1
  (9007199254740991). Không bao giờ là số thực.
- `day` là `YYYY-MM-DD`, `start`/`end` là `HH:MM` 24 giờ từ `00:00` tới `23:59`, giờ
  Asia/Ho_Chi_Minh. Đúng định dạng đó: đủ hai chữ số, không dấu, không khoảng trắng.
- Id địa điểm có dạng `p` + 3 chữ số (`p001`); id món là `item_id` của `menu_items`.
- Mọi endpoint **cần đăng nhập**: `Authorization: Bearer <access token của Supabase Auth>`, như
  `posts.md` mục 1. Không có chế độ khách: model tốn tiền và thời gian máy.
- Body (chỉ hai endpoint `POST`): `Content-Type: application/json`, tối đa **128 KiB** (131072 byte), là một object. Lớn hơn
  `posts.md` vì 20 tin nhắn × 2000 ký tự tiếng Việt có thể tới khoảng 120 KB.
- Hai endpoint `POST` lưu tin của người dùng rồi trả `202` ngay; câu trả lời của Agent tới sau qua
  Supabase Realtime (4.1, 4.2, 4.8). Không request HTTP nào phải chờ Agent.
- `message` của vi phạm, `text` và `warnings` viết bằng tiếng Việt, để web hiện thẳng cho người dùng.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa câu SQL, tên bảng, token, khoá model hay nội dung thô model trả về). Thành viên thêm:
chỉ những gì bảng ghi.

| Slug                     | Status | Title                                  | When                                                                                                                                  | Extra member                                                                                |
| ------------------------ | ------ | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| `invalid-json`           | 400    | Malformed JSON                         | body không phải JSON hợp lệ (kể cả body rỗng)                                                                                         |                                                                                             |
| `validation`             | 400    | Invalid request                        | body sai luật ở mục 4.1 hoặc 4.2, hoặc `placeIds` có id không tồn tại                                                                 | `errors`: mỗi trường sai một `{ "pointer", "detail" }`; `pointer` là JSON Pointer vào body |
| `unauthenticated`        | 401    | Authentication required                | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`                                        |                                                                                             |
| `method-not-allowed`     | 405    | Method not allowed                     | method không đúng. Kèm header `Allow` (`POST`, hoặc `GET, HEAD` ở 4.6, 4.7)                                                                                        |                                                                                             |
| `body-too-large`         | 413    | Request body too large                 | body lớn hơn 128 KiB                                                                                                                  |                                                                                             |
| `unsupported-media-type` | 415    | Unsupported media type                 | `Content-Type` thiếu hoặc không phải `application/json` (cho phép tham số như `; charset=utf-8`)                                      |                                                                                             |
| `internal`               | 500    | Internal error                         | mọi lỗi khác của server. `detail` là một câu cố định                                                                                  |                                                                                             |
| `agent-failed`           | 502    | The planning agent gave no usable answer | model trả lời nhưng không dùng được: không ra JSON đúng mục 3 sau 1 lần nhắc lại, không còn ứng viên nào có thật, hoặc hết giới hạn mà chưa có bản lịch nào |                                                                                             |
| `agent-unavailable`      | 503    | The planning agent is unavailable      | api chưa cấu hình model (`LLM_GATEWAY_*`), không kết nối được gateway, hoặc gateway trả 429/5xx                                       |                                                                                             |
| `database-unavailable`   | 503    | Database unavailable                   | api chưa cấu hình database, hoặc không kết nối được                                                                                   |                                                                                             |
| `conversation-not-found` | 404    | Conversation not found                 | `conversationId` (4.1, 4.2) hoặc `{id}` (4.7) không phải cuộc của người gọi: không tồn tại, của người khác, hay `{id}` sai dạng. Cùng một body cho mọi trường hợp |                                                                                             |
| `trip-not-found`         | 404    | Trip not found                         | nhóm của lượt (`tripId` của 4.1, 4.2, hoặc nhóm mà tin `candidates` mới nhất của cuộc ghi ở 4.2) không phải một nhóm mà người gọi là thành viên: không tồn tại, người gọi chưa vào hoặc đã rời nhóm. Cùng một body cho mọi trường hợp, như `itineraries.md` |                                                                                             |
| `turn-in-progress`       | 409    | A turn of this conversation is still running | `conversationId` (4.1, 4.2) là cuộc mà một lượt của người gọi vẫn đang chạy: tin người dùng của lượt đó đã lưu, tin Agent kết thúc nó chưa có (bước 6a) |                                                                                             |

Thứ tự kiểm tra của hai endpoint `POST`, dừng ở bước đầu tiên sai:

0. Method là `POST`, không thì `405` (không cần token). `OPTIONS` do lớp CORS trả lời.
1. Token hợp lệ, không thì `401`.
2. `Content-Type`, không thì `415`.
3. Kích thước body, không thì `413`.
4. JSON hợp lệ, không thì `400 invalid-json`.
5. Các trường theo mục 4.1 / 4.2, không thì `400 validation` liệt kê **mọi** trường sai.
6. Chỉ `/agent/schedule`: mọi `placeIds` có trong database, không thì `400 validation` với pointer
   `/placeIds/<i>`. Database không dùng được thì `503 database-unavailable`.
6a. Có `conversationId` (luôn có ở 4.2) mà một lượt 4.1 hay 4.2 của người gọi trong cuộc đó vẫn đang chạy
   thì `409 turn-in-progress`, model không chạy và không lưu gì. Bước này giữ chỗ cho lượt **trước khi**
   đọc cuộc (phần kế hoạch còn lại, 4.4, được đọc sau khi giữ chỗ), nên hai request song song cho cùng một
   cuộc không cùng được `202` với cùng phần còn lại: một trong hai nhận `409`. Chỗ được giữ tới khi lượt
   chạy nền lưu tin Agent của nó (hay hết 120 giây), hoặc tới khi request dừng ở một bước sau với lỗi.
   Cuộc mới (không có `conversationId`) được giữ chỗ ngay khi tạo, trước `202`. Chỗ giữ nằm trong tiến
   trình api (Render chạy một tiến trình): server khởi động lại thì lượt đang chạy mất (4.1) và cuộc không
   bị chặn.
6b. Có `conversationId` (luôn có ở 4.2) thì đó phải là cuộc của người gọi, không thì `404 conversation-not-found`.
   Database không dùng được thì `503 database-unavailable`. Bước này chạy trước model, để không tốn
   lượt model cho một cuộc không được phép.
6c. Chỉ `/agent/schedule`: mọi `placeIds` phải là ứng viên của tin `candidates` **mới nhất** trong cuộc đó
   (xác nhận 1 chỉ chọn trong những gì Agent đã đề xuất), không thì `400 validation` với pointer
   `/placeIds/<i>` cho từng id lạ. Cuộc chưa có tin `candidates` nào thì mọi id đều lạ. Cùng bước: tin đó
   có `tripId` (4.7) mà body gửi một `tripId` khác thì thêm lỗi pointer `/tripId`.
6d. Lượt có nhóm (4.1: `tripId` của body; 4.2: `tripId` của tin `candidates` mới nhất, không có thì của
   body) thì người gọi phải là thành viên của nhóm đó **lúc này**, không thì `404 trip-not-found`.
   Database không dùng được thì `503 database-unavailable`. Server đọc nhóm ở bước này và đặt ba trường
   nhóm của TripRequest theo nhóm (mục 3 "Lượt có nhóm") trước khi model chạy.
7. Model đã cấu hình, không thì `503 agent-unavailable`.
8. Chỉ `/agent/schedule`: tải menu và thời gian đi giữa các điểm của `placeIds`, không được thì
   `503 database-unavailable`. Rồi lưu tin `selection` (4.7) vào cuộc; không lưu được thì
   `503 database-unavailable` (hoặc `404 conversation-not-found` nếu cuộc vừa bị xoá) và model không
   chạy. Lưu được thì trả `202`; Agent chạy ở nền, lỗi lúc chạy là một tin `error` (4.2, 4.7).
8. Chỉ `/agent/suggest`: lưu tin cuối của `messages` (kèm `answers`) vào cuộc, tạo cuộc mới nếu không
   có `conversationId`. Không lưu được thì `503 database-unavailable` (hoặc `404
   conversation-not-found` nếu cuộc vừa bị xoá) và model không chạy. Lưu được thì trả `202`; Agent
   chạy ở nền, lỗi lúc chạy không là response mà là một tin `error` (4.1, 4.7).

Thứ tự kiểm tra của hai endpoint `GET` (4.6, 4.7):

0. Method là `GET` hoặc `HEAD`, không thì `405` kèm `Allow: GET, HEAD`.
1. Token hợp lệ, không thì `401`.
2. Chỉ 4.7: `{id}` là uuid dạng có gạch (36 ký tự) và là cuộc của người gọi, không thì
   `404 conversation-not-found`.
3. Database không dùng được thì `503 database-unavailable`.

Client rẽ nhánh theo `type`, không theo `title` hay `detail`. Gặp `type` lạ thì xử theo `status`
(4xx: hiện `detail`, không thử lại; 5xx: như `internal`).

## 3. Tài nguyên

### TripRequest

Yêu cầu chuyến đi mà Agent rút ra từ hội thoại (4.1), và client gửi lại nguyên văn ở bước xếp lịch (4.2).

```json
{
  "day": "2026-12-05",
  "start": "09:00",
  "end": "21:00",
  "people": 4,
  "budgetPerPersonVnd": 500000,
  "interests": ["bảo tàng", "cà phê"]
}
```

| Trường               | Luật                                                                                  |
| -------------------- | ------------------------------------------------------------------------------------- |
| `day`                | ngày có thật, định dạng mục 1                                                         |
| `start`, `end`       | định dạng mục 1, `end` sau `start`                                                    |
| `people`             | số nguyên từ 1 tới 20                                                                 |
| `budgetPerPersonVnd` | số nguyên từ 0 tới 2⁵³−1: mức chi tối đa của **mỗi người** cho cả ngày, chưa tính đi lại |
| `interests`          | mảng 0–10 chuỗi, mỗi chuỗi 1–40 ký tự                                                  |
| `groupBudgetVnd`     | không bắt buộc (vắng hoặc `null`: đi một mình hoặc nhóm không đặt tổng). Số nguyên từ 0 tới 2⁵³−1: **tổng tiền cả nhóm** cho cả ngày |
| `memberCapsVnd`      | không bắt buộc (vắng: không ai đặt trần). Mảng 0–20 số nguyên từ 0 tới 2⁵³−1, không dài hơn `people`: mức trần riêng của từng thành viên có đặt |

Mức mỗi người **hiệu lực** là số nhỏ nhất trong `budgetPerPersonVnd` và các `memberCapsVnd`: lịch chung
một giá cho mọi người, nên người có trần thấp nhất quyết định. Server trả lại hai trường mới chỉ khi
request có chúng.

**Lượt có nhóm** (`tripId`, 4.1 và 4.2; nhóm của `docs/contract/trips.md`). Mức tiền của nhóm, đọc lúc lượt
bắt đầu (bước 6d), là trần: request (body ở 4.2, `request` model rút ra ở 4.1) chỉ **siết** được, không bao
giờ **nới**. Nhờ vậy một ngày của chuyến nhiều ngày vẫn gửi được phần của ngày đó. Server đặt:

- `people`: luôn là số thành viên của nhóm, request ghi gì cũng vậy.
- `groupBudgetVnd`: số nhỏ hơn trong `groupBudgetVnd` của request (nếu có) và `budgetVnd` của nhóm; request
  không có thì là `budgetVnd` của nhóm.
- `memberCapsVnd`: request chỉ mang số tiền, không mang id người dùng, nên một số trong đó không gắn với thành
  viên nào và không thể là cap của người ngoài nhóm. Gọi `b` là số nhỏ nhất trong `memberCapsVnd` của
  request. Request không có `memberCapsVnd` (hay mảng rỗng), hoặc `b` không thấp hơn cap thấp nhất mà một
  thành viên đã đặt, thì `memberCapsVnd` là các cap thành viên đã đặt (không ai đặt thì `[]`), các số của
  request bị bỏ vì chúng không siết gì. `b` thấp hơn mọi cap của nhóm (hoặc chưa ai đặt cap) thì mỗi thành
  viên có cap `b`: mảng gồm `b` lặp lại bằng số thành viên. Như vậy cap của mỗi thành viên là số nhỏ hơn trong
  `b` và cap của người đó trên nhóm, và mức mỗi người hiệu lực (mục 3) không bao giờ cao hơn của nhóm.

`budgetPerPersonVnd` của request vẫn là trần riêng của lịch này. Ở 4.1 server đặt ba trường đó trong
`request` model rút ra (cả của bước lập kế hoạch) và báo cho model biết nhóm có mấy người và mức tiền của
nhóm; ở 4.2 server đặt trong `request` của body trước khi viết brief cho Agent, nên `compute_cost`,
`validate_plan` và lần kiểm tra cuối (mục 4.5) đều dùng các số đã đặt. Lưu vào nhóm (`itineraries.md` mục
3.2) vẫn so cả chuyến với mức tiền của nhóm. Không có nhóm thì không đổi gì: lịch đi một mình hay nhóm
không lưu trên server, ba trường lấy từ request như cũ.

### Candidate

Một điểm Agent đề xuất, hoặc server thêm cho đủ điểm (mục 4.1). Mọi trường trừ `score` và `reason` do server
điền từ `places`.

```json
{
  "placeId": "p001",
  "name": "Bảo tàng Chứng tích Chiến tranh",
  "category": "museum",
  "district": "Quận 3",
  "indoorOutdoor": "indoor",
  "ticketPriceVnd": 60000,
  "score": 9,
  "reason": "Bảo tàng trong nhà, mở 7:30–17:30, hợp sở thích bảo tàng của nhóm."
}
```

| Trường           | Luật                                                                      |
| ---------------- | ------------------------------------------------------------------------- |
| `ticketPriceVnd` | số nguyên, hoặc `null` khi dữ liệu không có giá vé                        |
| `score`          | số nguyên 0–10, độ hợp với yêu cầu do model chấm; `0` ở điểm server thêm (model chưa chấm) |
| `reason`         | một câu tiếng Việt, tối đa 300 ký tự                                       |
| `addedByServer`  | `true` khi server thêm điểm này cho đủ điểm (mục 4.1); không có (không phải `false`) khi Agent chọn. Web cho người dùng phân biệt hai loại |

### ScheduleReply

```json
{
  "text": "Lịch 3 điểm, mỗi người khoảng 166.000đ.",
  "stops": [
    {
      "placeId": "p001",
      "name": "Bảo tàng Chứng tích Chiến tranh",
      "start": "09:00",
      "end": "10:30",
      "travelMinutesFromPrevious": null,
      "items": [{ "itemId": "p001-m1", "name": "Vé thông thường (người lớn)", "unitPriceVnd": 60000, "quantity": 1 }],
      "costPerPersonVnd": 60000
    },
    {
      "placeId": "p091",
      "name": "Bánh mì Huỳnh Hoa",
      "start": "11:00",
      "end": "11:45",
      "travelMinutesFromPrevious": 8,
      "items": [{ "itemId": "p091-m1", "name": "Bánh mì Huynh Hoa trứ danh", "unitPriceVnd": 78000, "quantity": 1 }],
      "costPerPersonVnd": 78000
    },
    {
      "placeId": "p126",
      "name": "Cà phê Vợt Cheo Leo",
      "start": "13:00",
      "end": "14:00",
      "travelMinutesFromPrevious": 8,
      "items": [{ "itemId": "p126-m2", "name": "Cà phê đá", "unitPriceVnd": 28000, "quantity": 1 }],
      "costPerPersonVnd": 28000
    }
  ],
  "cost": { "perPersonVnd": 166000, "people": 4, "totalVnd": 664000, "budgetPerPersonVnd": 500000 },
  "violations": [],
  "complete": true,
  "limitReached": false,
  "toolCalls": 3,
  "seconds": 4.218,
  "repairRounds": 0,
  "violationsBlocked": [],
  "warnings": [],
  "ruleWarnings": [
    {
      "rule": "rain-unchecked",
      "message": "Chưa có dự báo thời tiết cho ngày 2026-12-05: chưa kiểm tra mưa ở Bánh mì Huỳnh Hoa (điểm ngoài trời).",
      "placeId": "p091"
    }
  ],
  "advice": [
    {
      "rule": "meal-missing",
      "message": "Lịch chưa có bữa tối (khoảng 18:00–20:30): các điểm đã chọn không còn điểm nào có món ăn mở giờ đó."
    },
    {
      "rule": "idle-gap",
      "message": "Từ 11:45 tới 13:00 lịch trống 67 phút ngoài 8 phút đi xe.",
      "placeId": "p126"
    },
    {
      "rule": "idle-gap",
      "message": "Lịch kết thúc lúc 14:00, còn trống 420 phút tới giờ kết thúc chuyến đi 21:00."
    },
    {
      "rule": "budget-underused",
      "message": "Mỗi người mới chi 166.000đ trên mức 500.000đ: còn chọn được món đặc trưng hơn hoặc thêm điểm tham quan, vui chơi; không thêm bữa ăn chỉ để tiêu cho đủ."
    }
  ]
}
```

| Trường                      | Luật                                                                                                   |
| --------------------------- | ------------------------------------------------------------------------------------------------------ |
| `stops`                     | theo thứ tự giờ. Chỉ gồm điểm có trong `placeIds` của request và món có thật của đúng điểm đó; phần model bịa bị bỏ ra và thành vi phạm. Có thể rỗng |
| `travelMinutesFromPrevious` | phút đi xe máy từ điểm trước theo `travel_times`; `null` ở điểm đầu                                    |
| `items[].quantity`          | số nguyên 1–20, **mỗi người**                                                                          |
| `items[].unitPriceVnd`      | giá trong `menu_items`, không bao giờ là giá model đưa                                                  |
| `costPerPersonVnd`          | tổng `unitPriceVnd × quantity` của điểm                                                                 |
| `cost.perPersonVnd`         | tổng `costPerPersonVnd`; `cost.totalVnd` = `perPersonVnd × people`. Phép tính tràn thì là 2⁵³−1         |
| `cost.budgetPerPersonVnd`   | mức mỗi người hiệu lực của TripRequest (thấp nhất trong `budgetPerPersonVnd` và `memberCapsVnd`)        |
| `cost.groupBudgetVnd`       | `groupBudgetVnd` của request; không có (không phải `null`) khi request không có                         |
| `violations`                | các vi phạm còn lại sau khi Agent đã sửa (mục 4.5). Rỗng khi lịch qua hết luật                          |
| `complete`                  | `true` khi và chỉ khi `violations` rỗng. `false`: web hiện cảnh báo đỏ, lịch chỉ là bản nháp            |
| `limitReached`              | `true` khi lượt đã thật sự chạm một giới hạn của mục 4.4: một lần gọi tool bị từ chối vì kế hoạch đã hết 12 lần (kể cả một lần server tự chạy khi mở lượt 4.2 mà không còn phần để chạy), hết 90 giây, hết 2 vòng sửa mà còn vi phạm, hoặc lịch do server tự xếp. Dùng đúng tới lần gọi tool cuối cùng rồi trả lời là **không** chạm giới hạn: `false`. Khi `true` web hiện cảnh báo đỏ, kể cả khi `complete` là `true`. Tin lưu trước 13 Dec 2026 không có trường này: đọc là `false` |
| `toolCalls`                 | số lần gọi tool của lượt 4.2 này (số nguyên 0–12), kể cả các lần server tự chạy (mục 4.4 "Mở lượt 4.2"). Tính vào giới hạn của kế hoạch: một lượt 4.2 nữa từ cùng tin `candidates` chỉ còn phần còn lại (mục 4.4). Tin lưu trước 14 Dec 2026 không có: đọc là `0` |
| `seconds`                   | thời gian Agent của lượt 4.2 này (số ≥ 0, làm tròn lên tới mili giây), tính vào kế hoạch như `toolCalls`. Tin lưu trước 14 Dec 2026 không có: đọc là `0` |
| `repairRounds`              | số vòng sửa của lượt 4.2 này (số nguyên 0–2): số lần server gửi vi phạm của một bản nháp lại cho Agent sửa (mục 4.4). Lịch server tự xếp mà không gọi model: `0`. Tin lưu trước 22 Dec 2026 không có: đọc là `0` |
| `violationsBlocked`         | `rule` (mã luật, mục 4.5) của mọi Violation tìm thấy ở các bản nháp đã gửi lại cho Agent sửa, theo thứ tự gặp, **giữ trùng** (một luật bắt ở hai vòng thì có hai lần). Vi phạm của bản nháp cuối (bản trả về, hay bản dừng vì hết vòng sửa) không có ở đây mà ở `violations`. Chỉ có mã luật, không tên người hay địa điểm. Không sửa vòng nào: `[]`. Tin lưu trước 22 Dec 2026 không có: đọc là `[]` |
| `warnings`                  | câu tiếng Việt về giới hạn đã chạm (hết lượt gọi tool, hết thời gian) hay phần đã bị bỏ                 |
| `ruleWarnings`              | cảnh báo của bộ luật (RuleWarning, bên dưới), theo thứ tự các điểm. **Không chặn**: không tính vào `complete`, không gửi lại cho Agent sửa. Luôn có mặt, có thể rỗng. Ví dụ trên: ngày không có dự báo nên luật mưa chưa chạy ở điểm ngoài trời p091. Tin lưu trước 13 Dec 2026 không có trường này: đọc là `[]` |
| `advice`                    | gợi ý của bước kiểm "ngày đi hợp lý" (mục 4.5) còn lại ở bản lịch trả về: thiếu bữa, trống giờ, ở quá lâu, đi vòng, còn dư nhiều tiền. Cùng dạng RuleWarning, theo thứ tự của bảng ở mục 4.5. **Không chặn**: không tính vào `complete`, không phải vi phạm, không chặn lưu. Luôn có mặt, có thể rỗng. Ví dụ trên: lịch dừng lúc 14:00 trong chuyến tới 21:00 nên thiếu bữa tối, trống giờ và mới tiêu 166.000đ. Tin lưu trước 30 Dec 2026 không có trường này: đọc là `[]` |

### Violation

```json
{ "rule": "over-budget", "message": "Mỗi người chi 520.000đ, vượt mức 500.000đ.", "amountVnd": 520000, "limitVnd": 500000 }
```

| Trường                   | Luật                                                                                     |
| ------------------------ | ---------------------------------------------------------------------------------------- |
| `rule`                   | mã luật ở mục 4.5. **Client phải chấp nhận mã nó không biết** (mục 5)                    |
| `message`                | một câu tiếng Việt cho người dùng                                                         |
| `placeId`                | có khi vi phạm gắn với một điểm, không có (không phải `null`) khi không gắn              |
| `amountVnd`, `limitVnd`  | chỉ có ở `over-budget` (`cost.perPersonVnd` và `cost.budgetPerPersonVnd`) và `over-group-budget` (`cost.totalVnd` và `cost.groupBudgetVnd`) |

### RuleWarning

```json
{ "rule": "rain-unchecked", "message": "Chưa có dự báo thời tiết cho ngày 2026-12-05: chưa kiểm tra mưa ở Bánh mì Huỳnh Hoa (điểm ngoài trời).", "placeId": "p091" }
```

Một điều người dùng cần biết mà bộ luật **không kiểm tra được**; không phải vi phạm. Cùng dạng với Violation.

| Trường    | Luật                                                                                                  |
| --------- | ----------------------------------------------------------------------------------------------------- |
| `rule`    | mã cảnh báo. Hiện có: `rain-unchecked`, `public-holiday` (mục 4.5). **Client phải chấp nhận mã nó không biết** (mục 5) |
| `message` | một câu tiếng Việt cho người dùng                                                                      |
| `placeId` | có khi cảnh báo gắn với một điểm, không có (không phải `null`) khi không gắn                           |

Mỗi phần tử của `advice` (ScheduleReply) có cùng ba trường này; `rule` của nó là một mã gợi ý của mục 4.5
"Ngày đi hợp lý", cũng là tập mở.

### Question

Một câu Agent hỏi lại, kèm lựa chọn để người dùng bấm (mục 4.1, 4.3).

```json
{ "id": "people", "text": "Nhóm bạn đi mấy người?", "options": ["1 người", "2 người", "4 người", "6 người"], "multiple": false }
```

| Trường     | Luật                                                                                                      |
| ---------- | --------------------------------------------------------------------------------------------------------- |
| `id`       | tập mở: `day`, `time`, `people`, `budget` hỏi các trường của TripRequest; `q1`…`q4` là câu Agent đề xuất. Client không rẽ nhánh theo `id` |
| `text`     | 1–120 ký tự                                                                                               |
| `options`  | 0–6 chuỗi, mỗi chuỗi 1–40 ký tự. Lựa chọn của `day`, `time`, `people`, `budget` do server tạo, không lấy từ model; ngày tính theo giờ Việt Nam lúc request |
| `multiple` | `true`: người dùng được chọn nhiều lựa chọn                                                               |

Độ dài tính như ở mục 3 (đơn vị UTF-16, như `maxLength` của trình duyệt). Client luôn cho tự nhập thêm
ngoài các lựa chọn.

## 4. Endpoint

### 4.1 `POST /agent/suggest` — hội thoại và đề xuất điểm (cần đăng nhập)

```json
{
  "messages": [
    { "role": "user", "text": "Mai 5/12 đi 4 người, 9h tới 21h, mỗi người 500k, thích bảo tàng với cà phê" }
  ]
}
```

| Trường            | Luật                                                                                              |
| ----------------- | ------------------------------------------------------------------------------------------------- |
| `messages`        | mảng 1–20 phần tử, phần tử cuối có `role` là `user`                                                |
| `messages[].role` | `user` hoặc `assistant`                                                                           |
| `messages[].text` | chuỗi 1–2000 ký tự, không chỉ toàn khoảng trắng                                                    |
| `conversationId`  | tuỳ chọn. Uuid dạng có gạch (36 ký tự) của một cuộc của người gọi (mục 4.6). Không có thì server tạo cuộc mới |
| `answers`         | tuỳ chọn. Mảng 1–4 `{ "question", "answer" }`, mỗi chuỗi 1–2000 ký tự: tin cuối là câu trả lời form câu hỏi (4.3). Chỉ để lưu và hiện lại; model không đọc trường này |
| `tripId`          | tuỳ chọn; vắng hoặc `null` là không có nhóm. UUID 36 ký tự của một nhóm mà người gọi là thành viên (bước 6d): lập lịch cho nhóm đó, ba trường nhóm của `request` đặt theo nhóm, không bao giờ nới hơn nhóm (mục 3 "Lượt có nhóm"). Sai dạng thì `400 validation` pointer `/tripId` |

Tin `assistant` là những câu Agent đã trả lời trước đó, client gửi lại để giữ ngữ cảnh. Server coi
chúng là lời nói, không phải kết quả tool hay dữ liệu.

**Lưu tin rồi trả `202`.** Server lưu tin **cuối** của `messages` (kèm `answers` nếu có) vào cuộc
**trước** khi chạy Agent. Không có `conversationId` thì server tạo cuộc mới, tên là tin đó bỏ khoảng
trắng đầu cuối, cắt còn 80 ký tự. Không lưu được thì trả lỗi như mục 2 (bước 8) và model không chạy:
câu trả lời chỉ tới client qua database, nên một lượt không lưu được thì không có ý nghĩa.

`202`:

```json
{ "conversationId": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77", "messageId": 1042, "contextLimit": 65536 }
```

| Trường           | Luật                                                                                     |
| ---------------- | ---------------------------------------------------------------------------------------- |
| `conversationId` | cuộc chứa lượt này: cuộc đã gửi lên, hoặc cuộc server vừa tạo. Không bao giờ `null`       |
| `messageId`      | `id` (4.7) của tin người dùng vừa lưu                                                    |
| `contextLimit`   | cửa sổ ngữ cảnh của model, server cấu hình (số nguyên ≥ 1), để client tính phần trăm của `contextTokens` |

**Câu trả lời của Agent.** Agent chạy ở nền với giới hạn của 4.4, cộng một mốc tổng **120 giây** cho
cả lượt. Lượt kết thúc bằng **đúng một** tin `assistant` trong cuộc (4.7) có `id > messageId`; client
nhận nó qua Supabase Realtime (4.8) hoặc 4.7. Tin đó là một trong ba dạng, phân biệt bằng `kind`:

```json
{
  "id": 1043,
  "role": "assistant",
  "kind": "question",
  "text": "Mình cần thêm thông tin để lên lịch: ngày đi, mức chi tối đa mỗi người. Bạn cho mình biết nhé?",
  "payload": {
    "questions": [
      {
        "id": "day",
        "text": "Bạn đi ngày nào?",
        "options": ["Hôm nay (2026-12-04)", "Ngày mai (2026-12-05)", "Chủ nhật tới (2026-12-06)"],
        "multiple": false
      },
      {
        "id": "budget",
        "text": "Mỗi người chi tối đa khoảng bao nhiêu?",
        "options": ["200.000đ mỗi người", "500.000đ mỗi người", "1.000.000đ mỗi người", "2.000.000đ mỗi người"],
        "multiple": false
      }
    ],
    "toolCalls": 0,
    "seconds": 2.481
  },
  "contextTokens": 3120,
  "createdAt": "2026-12-05T02:13:52.870Z"
}
```

```json
{
  "id": 1043,
  "role": "assistant",
  "kind": "candidates",
  "text": "Mình chọn 8 điểm hợp với bảo tàng và cà phê, bạn bỏ hoặc ghim rồi bấm Xếp lịch nhé.",
  "payload": {
    "request": {
      "day": "2026-12-05",
      "start": "09:00",
      "end": "21:00",
      "people": 4,
      "budgetPerPersonVnd": 500000,
      "interests": ["bảo tàng", "cà phê"]
    },
    "candidates": [
      {
        "placeId": "p001",
        "name": "Bảo tàng Chứng tích Chiến tranh",
        "category": "museum",
        "district": "Quận 3",
        "indoorOutdoor": "indoor",
        "ticketPriceVnd": 60000,
        "score": 9,
        "reason": "Bảo tàng trong nhà, mở 7:30–17:30, hợp sở thích bảo tàng của nhóm."
      }
    ],
    "warnings": [],
    "limitReached": false,
    "toolCalls": 4,
    "seconds": 11.274
  },
  "contextTokens": 9840,
  "createdAt": "2026-12-05T02:13:52.870Z"
}
```

```json
{
  "id": 1043,
  "role": "assistant",
  "kind": "error",
  "text": "Agent chưa trả lời được, bạn thử lại nhé.",
  "payload": { "type": "agent-failed", "status": 502, "toolCalls": 3, "seconds": 41.207, "repairRounds": 0, "violationsBlocked": [] },
  "contextTokens": null,
  "createdAt": "2026-12-05T02:15:52.870Z"
}
```

- `question`: còn thiếu ngày, khung giờ, số người hoặc mức chi; hoặc tin nhắn không phải chuyện lập lịch
  ở TP.HCM, khi đó `text` từ chối ngắn gọn và hỏi lại về chuyến đi. Agent không trả lời câu hỏi tự do.
- `tripId` của `payload` dạng `candidates`: nhóm của lượt (bước 6d), không có (không phải `null`) khi lượt
  không có nhóm. Khi có, `request` đã mang ba trường của nhóm, và 4.2 trong cuộc này dùng nhóm đó.
- `candidates`: 1–12 điểm, mỗi `placeId` một lần: trước là các điểm Agent chọn, xếp theo `score` giảm
  dần; sau là các điểm server thêm (nếu có). Chỉ gồm điểm có giờ mở và ít nhất một món (data/README.md).
  Id model đưa mà không có trong dữ liệu bị bỏ và ghi một câu vào `warnings`. Bỏ xong không còn điểm nào
  thì là tin `error` với `agent-failed`.
- **Đủ điểm cho cả khung giờ.** Số điểm tối thiểu `<m>` theo độ dài khung giờ của `request`: 8 khi khung
  giờ không quá 8 tiếng, thêm 1 cho mỗi tiếng trọn sau đó, tối đa 12 (9 tiếng: 9; từ 12 tiếng: 12). Một
  ngày dài cần nhiều điểm hơn để lịch kín tới giờ kết thúc. Bỏ xong mà Agent còn dưới `<m>` điểm thì server
  thêm bằng code (không gọi model) cho đủ `<m>`, chỉ lấy điểm **đủ điều kiện**: mở cửa ngày `request.day`
  (`opening_hours` của thứ đó có ít nhất một khung), có ít nhất một món, chưa có trong danh sách.
  **Thứ tự gốc**: trước các điểm mà các lần `search_places` của lượt này (của model hay của bước lập kế
  hoạch, mục 4.4) đã trả về, theo thứ tự chúng hiện ra; rồi các điểm còn lại của dữ liệu, điểm trùng nhiều
  sở thích hơn trước (so `interests` của điểm với `request.interests` và sở thích trong hồ sơ của
  `get_profile`), bằng nhau thì theo `placeId`. Server thêm từng điểm một, mỗi lần là điểm đầu tiên theo
  thứ tự gốc thoả điều kiện đầu tiên còn áp dụng được trong ba điều kiện sau:
  1. **Bữa ăn.** Khung giờ có bữa trưa hay bữa tối (mục 4.5 "Ngày đi hợp lý") mà danh sách có dưới 2
     **điểm ăn** cho bữa đó: lấy một điểm ăn cho bữa đó, bữa trưa trước. Điểm ăn cho một bữa là điểm loại
     `restaurant` hoặc `street_food` mở ít nhất 30 phút liền trong khung bữa đó của ngày đi, tính trong
     khung giờ chuyến đi. Dữ liệu không còn điểm ăn nào cho bữa đó thì bỏ qua điều kiện này.
  2. **Đa dạng.** Lấy điểm mà loại (`category`) của nó đang có dưới 3 điểm trong danh sách.
  3. Không còn điểm nào như vậy thì lấy điểm đầu tiên theo thứ tự gốc.

  Danh sách đã đủ `<m>` mà còn thiếu điểm ăn cho một bữa thì server vẫn thêm theo điều kiện 1, cho tới khi
  mỗi bữa có 2 điểm ăn hoặc danh sách có 12 điểm. Điểm thêm có `addedByServer: true`, `score` 0 và `reason`
  đúng câu `Server thêm cho đủ điểm: mở cửa ngày đi và có món trong dữ liệu.`
- Dữ liệu không có đủ điểm đủ điều kiện để tới `<m>` thì `candidates` có ít hơn `<m>` điểm và `warnings` có câu
  `Chỉ có <n> điểm để chọn: dữ liệu không còn điểm nào khác mở cửa ngày <day> và có món, chưa đủ <m>.`
  (`<n>` là số phần tử của `candidates`, `<day>` là `request.day`, `<m>` là số điểm tối thiểu ở trên), sau
  câu về id bị bỏ nếu có. Danh sách ngắn không bao giờ im lặng.
- `limitReached`, `toolCalls`, `seconds` của `payload` dạng `candidates`: phần giới hạn lượt này đã dùng
  (mục 4.4). `limitReached` là `true` khi lượt thật sự chạm phần của các lượt 4.1 (mục 4.4): một lần gọi
  tool bị từ chối vì đã đủ 7 lần, hoặc hết 65 giây. Dùng đủ 7 lần rồi trả lời mà không gọi thêm là `false`. Khi `true` `warnings` ghi giới hạn đã chạm và web hiện cảnh báo đỏ trên danh sách điểm, như ScheduleReply. `toolCalls` (số
  nguyên 0–12) là số lần gọi tool của lượt, kể cả các lượt tìm server tự chạy; `seconds` (số ≥ 0, làm tròn
  lên tới mili giây) là thời gian Agent của lượt, từ lúc Agent bắt đầu tới khi có câu trả lời. Lượt 4.2 sau
  tin này trong cùng cuộc chỉ còn phần kế hoạch còn lại (mục 4.4). Tin lưu trước 14 Dec 2026 không có ba
  trường: đọc là `false`, `0`, `0`.
- `toolCalls`, `seconds` của `payload` dạng `question`: như của dạng `candidates`, phần giới hạn lượt hỏi
  lại đã dùng. Một lượt hỏi lại vẫn thuộc kế hoạch, nên lượt 4.1 sau nó chỉ còn phần còn lại, không có
  giới hạn mới (mục 4.4). Tin lưu trước 14 Dec 2026 không có hai trường: đọc là `0`, `0`.
- `limitReached` của `payload` dạng `question`: chỉ có, và là `true`, ở tin `question` kết thúc kế hoạch vì
  kế hoạch đã hết phần của lượt 4.1 (mục 4.4 "Lượt 4.1 không còn phần nào", hay hết 65 giây khi chưa biết
  `request`, bên dưới); vắng là `false`. Lượt 4.1
  sau tin đó mở kế hoạch mới.
- **Hết 65 giây trước khi model chọn xong.** Nếu lượt đã biết `request` (bước lập kế hoạch của 4.4 đã ra
  `request` hợp lệ), server không trả lỗi mà trả tin `candidates` do code chọn, không gọi model nữa:
  `candidates` lấy đúng như cách thêm cho đủ điểm ở trên (điểm ăn cho từng bữa trước, rồi các điểm các
  lượt `search_places` của lượt đã trả về), mọi điểm là điểm server thêm; `limitReached` là `true` và `warnings` có câu
  `Agent đã hết 65 giây của bước đề xuất trước khi chọn xong; đây là các điểm server lấy từ những lượt tìm đã chạy.`
  Chưa biết `request` mà các lượt `search_places` của lượt đã trả về ít nhất một điểm: server cũng không
  trả lỗi mà trả tin `question` có `questions` rỗng, `limitReached` `true` (tin này kết thúc kế hoạch, mục
  4.4) và `text` theo mẫu
  `Agent đã hết 65 giây của bước đề xuất trước khi hiểu đủ yêu cầu. Các điểm đã tìm thấy: <tên>. Bạn gửi lại yêu cầu chuyến đi (ngày, giờ, số người, mức chi mỗi người) để bắt đầu một kế hoạch mới nhé.`
  với `<tên>` là tên (từ dữ liệu) của tối đa 5 điểm đầu tiên các lượt tìm đã trả về, theo thứ tự chúng hiện
  ra, cách nhau `, `. Chỉ khi chưa biết `request` và chưa tìm được điểm nào, hoặc đã biết `request` mà dữ
  liệu không có điểm nào đủ điều kiện, mới là tin `error` với `agent-failed`.
- `request` theo luật của TripRequest (mục 3). Model rút ra giá trị sai luật thì server coi như còn
  thiếu và trả `question`.
- `questions` của dạng `question`: 0–4 Question (mục 3), **luôn có mặt**. Có câu hỏi khi bước lập kế
  hoạch (mục 4.4) biết trường nào còn thiếu (mỗi trường thiếu một câu, theo thứ tự `day`, `time`,
  `people`, `budget`, rồi tới câu Agent đề xuất về điều khác). Rỗng khi `text` là câu hỏi tự do hay lời
  từ chối; câu hỏi do vòng tool trả luôn rỗng.
- `contextTokens` của `question` và `candidates`: ngữ cảnh lớn nhất model đã dùng trong lượt, để client
  cho thấy hội thoại chiếm bao nhiêu so với `contextLimit`. Là `prompt_tokens + completion_tokens` lớn
  nhất trong các lần gọi model của lượt (số nguyên ≥ 0, theo `usage` mà gateway báo); `null` khi gateway
  không báo `usage` cho lần gọi nào. Có thể lớn hơn `contextLimit` nếu cấu hình sai; client hiện tối đa 100%.
- `error`: lượt không ra câu trả lời. `payload.type` là `agent-failed`, `agent-unavailable`,
  `database-unavailable` hoặc `internal` (mục 2), `payload.status` là status của type đó; quá 120 giây là
  `agent-failed`. `text` là một câu tiếng Việt cho người dùng. `payload.toolCalls`, `payload.seconds`: như
  của dạng `candidates`, phần giới hạn lượt lỗi đã dùng; chúng **tính** vào kế hoạch (4.4), nên một lượt
  đã tốn lần gọi tool rồi lỗi không được thử lại miễn phí. Lượt quá 120 giây ghi `seconds` là thời gian
  lượt đã chạy và `toolCalls` là mọi lần gọi tool lượt đó còn được dùng (phần của lượt 4.1, hay phần kế
  hoạch còn lại ở 4.2). Tin lưu trước 14 Dec 2026 không có hai trường: đọc là `0`, `0`.
  `payload.repairRounds`, `payload.violationsBlocked`: như của ScheduleReply (mục 3), các vòng sửa và vi
  phạm đã chặn trước khi lỗi; lượt 4.1 luôn `0`, `[]`. Lượt quá 120 giây ghi `0`, `[]`: lượt bị cắt giữa
  chừng nên server không còn biết các vòng đã chạy. Tin lưu trước 22 Dec 2026 không có: đọc là `0`, `[]`.
- Server khởi động lại giữa lượt thì lượt mất, không có tin nào. Client coi lượt là hỏng sau
  **130 giây** không thấy tin Agent và cho người dùng thử lại.
- Gửi tiếp vào cùng cuộc khi lượt trước chưa xong bị chặn: `409 turn-in-progress` (bước 6a của mục 2),
  không lưu gì. Client chờ tin Agent của lượt đang chạy (4.8) rồi mới gửi lại.

### 4.2 `POST /agent/schedule` — xếp lịch (cần đăng nhập)

```json
{
  "request": {
    "day": "2026-12-05",
    "start": "09:00",
    "end": "21:00",
    "people": 4,
    "budgetPerPersonVnd": 500000,
    "interests": ["bảo tàng", "cà phê"]
  },
  "placeIds": ["p001", "p091", "p126"],
  "pinnedIds": ["p091"],
  "droppedIds": ["p047"],
  "conversationId": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77"
}
```

| Trường           | Luật                                                                                |
| ---------------- | ----------------------------------------------------------------------------------- |
| `request`        | một TripRequest (mục 3)                                                             |
| `placeIds`       | mảng 1–12 id dạng `p` + 3 chữ số, không trùng: các điểm người dùng giữ lại sau xác nhận 1, theo thứ tự hiện trên thẻ. Mỗi id phải nằm trong `candidates` của tin `candidates` mới nhất của cuộc (bước 6c) |
| `pinnedIds`      | tuỳ chọn, mặc định `[]`. Mảng 0–12 id, không trùng, mỗi id phải có trong `placeIds`: các điểm người dùng ghim. **Điểm đã ghim bắt buộc có trong lịch**: Agent được báo điểm nào đã ghim, và lịch thiếu một điểm ghim là vi phạm `pinned-missing` (mục 4.5), được gửi lại cho Agent sửa như mọi vi phạm khác |
| `droppedIds`     | tuỳ chọn, mặc định `[]`. Mảng 0–12 id dạng `p` + 3 chữ số, không trùng, không id nào có trong `placeIds`: các điểm người dùng bỏ. Chỉ để lưu và hiện lại; không tra database (bước 6 chỉ tra `placeIds`) |
| `conversationId` | **bắt buộc**. Uuid dạng có gạch (36 ký tự) của một cuộc của người gọi (mục 4.6), có tin `candidates` vừa hiện |
| `tripId`         | tuỳ chọn; vắng hoặc `null` là không gửi. UUID 36 ký tự. Tin `candidates` mới nhất của cuộc có `tripId` thì **nhóm đó** là nhóm của lượt, body không đổi được: gửi một `tripId` khác là `400 validation` pointer `/tripId` (bước 6c). Tin đó không có `tripId` thì `tripId` của body (nếu có) là nhóm của lượt |

**Nhóm của lượt.** Có nhóm thì server kiểm tra lại người gọi còn là thành viên (bước 6d, mỗi lần gọi, kể cả
khi 4.1 đã kiểm tra) rồi đặt `people`, `groupBudgetVnd`, `memberCapsVnd` của `request` theo nhóm lúc này
(mục 3 "Lượt có nhóm"): `people` là của nhóm, body chỉ siết được tổng và cap, như phần của một ngày trong
chuyến nhiều ngày, không nới được. `cost.people` của ScheduleReply vì vậy là số thành viên, còn
`cost.budgetPerPersonVnd` và `cost.groupBudgetVnd` không bao giờ cao hơn của nhóm.

**Lưu tin rồi trả `202`.** Server tải menu và thời gian đi, rồi lưu một tin `selection` (4.7) vào
cuộc **trước** khi chạy Agent, như 4.1. Không lưu được thì trả lỗi như mục 2 (bước 8) và model không
chạy.

`202` giống hệt 4.1: `{ "conversationId", "messageId", "contextLimit" }`, `messageId` là `id` của tin
`selection` vừa lưu.

**Câu trả lời của Agent.** Agent chạy ở nền với giới hạn của 4.4, cộng mốc tổng **120 giây** cho cả
lượt, như 4.1. Lượt kết thúc bằng **đúng một** tin `assistant` có `id > messageId`, nhận qua 4.8 hoặc
4.7, là một trong hai dạng:

```json
{
  "id": 1051,
  "role": "assistant",
  "kind": "schedule",
  "text": "Lịch 3 điểm, mỗi người khoảng 166.000đ.",
  "payload": { "text": "Lịch 3 điểm, mỗi người khoảng 166.000đ.", "stops": ["…"], "cost": { "…": "…" }, "violations": [], "complete": true, "warnings": [] },
  "contextTokens": null,
  "createdAt": "2026-12-05T02:16:40.002Z"
}
```

- `schedule`: `payload` là một ScheduleReply đầy đủ (mục 3; ví dụ trên lược `stops` và `cost`), `text`
  là `text` của nó. Agent chỉ được xếp các điểm trong `placeIds`, không nhất thiết dùng hết.
  `complete` false vẫn là tin `schedule`, không phải `error`.
- `error`: như 4.1 (`payload.type` là `agent-failed`, `agent-unavailable`, `database-unavailable`
  hoặc `internal`; quá 120 giây là `agent-failed`).
- Server khởi động lại giữa lượt, client chờ quá 130 giây, gửi tiếp khi lượt chưa xong: như 4.1.

### 4.3 Câu trả lời và việc client làm

| Câu trả lời                          | Thử lại?                     | Client làm gì                                                        |
| ------------------------------------ | ---------------------------- | -------------------------------------------------------------------- |
| tin Agent `question` (4.1)           | không                        | hiện `text` và form `questions` (bấm lựa chọn hoặc tự nhập); ghép câu trả lời thành một tin `user`, mỗi câu một dòng `<câu hỏi>: <trả lời>`, rồi gửi lại cả hội thoại. Server coi tin đó là lời nói như mọi tin khác |
| tin Agent `candidates` (4.1)         | không                        | hiện điểm, cho bỏ/ghim, nút Xếp lịch gửi 4.2; `limitReached` true thì thêm cảnh báo đỏ ghi giới hạn đã chạm |
| tin Agent `schedule` (4.2), `complete` true | không                 | hiện lịch và chi tiêu; `limitReached` true thì thêm cảnh báo đỏ ghi giới hạn đã chạm. `ruleWarnings` khác rỗng thì hiện từng `message` như một ghi chú (không đỏ) và không ghi là đã kiểm tra mưa. `advice` khác rỗng thì hiện từng `message` như một gợi ý (không đỏ, không chặn lưu) |
| tin Agent `schedule` (4.2), `complete` false| người dùng quyết định | hiện lịch kèm cảnh báo đỏ và từng `message` của vi phạm               |
| `401`                                | sau khi làm mới phiên        | làm mới phiên Supabase; không được thì đưa về trang đăng nhập          |
| `400`, `405`, `413`, `415`           | không                        | lỗi của client; hiện `detail`                                         |
| `502 agent-failed`                   | có, khi người dùng bấm lại   | "Agent chưa trả lời được, thử lại"                                    |
| `503 agent-unavailable`              | sau ít phút                  | "Agent đang tạm nghỉ"                                                 |
| `503 database-unavailable`, `500`    | có, giãn cách 1 s, 2 s, 4 s  | báo thử lại sau                                                       |
| `404 conversation-not-found`         | không                        | cuộc đã mất hoặc không phải của người dùng: mở cuộc mới               |
| `404 trip-not-found`                 | không                        | người dùng không (còn) ở trong nhóm: bỏ chọn nhóm, lập lịch riêng hoặc chọn nhóm khác |
| `409 turn-in-progress`               | có, khi người dùng bấm lại   | "Agent vẫn đang trả lời tin trước của cuộc này": đợi tin Agent của lượt đó (4.8) rồi gửi lại; tin người dùng chưa được lưu |
| `202` của 4.1 hoặc 4.2               | không                        | mở/giữ cuộc `conversationId`, chờ tin Agent theo 4.8; "Dừng" chỉ ngừng chờ, không huỷ lượt ở server |
| tin Agent `error` (4.1, 4.2)         | theo `payload.type`          | xử như problem cùng `type`/`status` ở các dòng trên (vd `agent-failed`: "Agent chưa trả lời được, thử lại") |

Thử lại sau một tin `error`: nếu tin người dùng ngay trước nó là `selection` thì gửi lại 4.2 với
`placeIds`, `pinnedIds`, `droppedIds` của tin đó và `request` của tin `candidates` gần nhất trước nó;
còn lại thì gửi lại 4.1. Tin `selection` không bao giờ nằm trong `messages` của 4.1: nó là thao tác
trên thẻ, không phải lời nói với model.

Hai endpoint `POST` chỉ **thêm** tin vào lịch sử chat, không đổi dữ liệu nào khác, nên không cần
`Idempotency-Key`: gọi lại sau khi lượt trước đã xong thì lịch sử có thêm một lượt nữa (gọi lại khi nó còn
chạy là `409 turn-in-progress`). Hai lần gọi giống nhau có thể ra hai kết
quả khác nhau vì model không tất định. Với cả hai, tin người dùng phải lưu được trước khi có `202`.

### 4.4 Vòng Agent và giới hạn

- Model chỉ tới được dữ liệu qua **7 tool**, và không tự tính tiền:

  | Tool              | Trả cho model                                                                                   | Có ở     |
  | ----------------- | ----------------------------------------------------------------------------------------------- | -------- |
  | `get_profile`     | `interests` (mã sở thích trong hồ sơ du lịch của người gọi) và `visitedPlaceIds`. Không có tên, email hay id người dùng | 4.1      |
  | `search_places`   | các điểm đã kiểm, lọc theo loại, quận, mức giá, sở thích, đang mở lúc nào                         | 4.1      |
  | `get_menu`        | món và vé của một điểm (`placeId`), hoặc của 1–12 điểm trong một lần gọi (`placeIds`, trả `{ "menus": [...] }`); giá là số nguyên VND. Ở 4.2 mỗi điểm kèm `name`, `category` (loại điểm, để Agent biết đâu là điểm ăn, đâu là quán cà phê), `indoorOutdoor`, `hoursThatDay` (giờ mở ngày đi) và `typicalDurationMin` | 4.1, 4.2 |
  | `get_travel_time` | phút xe máy giữa hai điểm (`fromPlaceId`, `toPlaceId`), hoặc giữa mọi cặp có thứ tự của 2–12 điểm trong một lần gọi (`placeIds`, trả `{ "minutes": [...] }`). Lần gọi có từ 3 điểm mà dữ liệu biết phút đi giữa mọi cặp thì trả thêm `shortestOrder`: mảng mọi `placeIds` theo thứ tự đi qua hết các điểm với tổng số phút ngắn nhất (bằng nhau thì thứ tự có điểm đứng trước trong `placeIds` ở vị trí khác nhau đầu tiên), để Agent xếp tuyến ít quay lại | 4.1, 4.2 |
  | `get_weather`     | của một ngày (`day`, mặc định ngày đi): khả năng mưa từng giờ, `rainyHours` (các giờ trên 60%), ngày lễ | 4.1, 4.2 |
  | `compute_cost`    | tiền mỗi người và cả nhóm, code thuần                                                            | 4.2      |
  | `validate_plan`   | kết quả các luật mục 4.5, code thuần: `violations` (vi phạm), `ok` (`true` khi không có vi phạm) và `advice` (gợi ý của "Ngày đi hợp lý", mục 4.5; không ảnh hưởng `ok`) | 4.2      |

  Hồ sơ và dự báo được server đọc một lần khi lượt bắt đầu; tool trả từ bản đó. Hồ sơ không đọc được
  hay ngày không có dự báo thì tool trả `{"error": ...}` cho model, lượt vẫn chạy. `visitedPlaceIds`
  rỗng cho tới khi có tính năng check-in.
- **Server kiểm mọi tham số của tool.** Tham số không có trong bảng dưới, sai kiểu hay ngoài khoảng thì
  tool không chạy và trả `{"error": ...}` nói tham số nào sai; lần gọi đó vẫn tính vào 12. Không tham số
  nào bị bỏ qua, cắt bớt hay kẹp vào khoảng trong im lặng. `null` coi như không gửi; chuỗi rỗng là sai.
  Tham số của stop và item cũng vậy. Việc kiểm chạy **trước mọi việc khác** của server với lần gọi đó,
  kể cả khi bước lập kế hoạch (bên dưới) đang bật: trước khi điền ngày đi cho một `search_places` không
  có `day`, và trước khi trả lại kết quả đã có của một lần gọi giống nó. `day` chỉ được điền khi vắng
  hoặc `null`; `day` sai kiểu là lỗi, không bị thay bằng ngày đi. Một `search_places` có `limit: 0` là
  lỗi dù lượt tìm cùng loại đã có kết quả.

  | Tool              | Tham số nhận                                                                                   |
  | ----------------- | ---------------------------------------------------------------------------------------------- |
  | `get_profile`     | không có                                                                                        |
  | `search_places`   | `category` (một trong 12 loại của `places`), `district` (chuỗi 1–60 ký tự), `maxPriceLevel` (số nguyên 1–4), `interest` (một trong 17 mã sở thích của `places`), `day` (`YYYY-MM-DD`), `openFrom`, `openUntil` (`HH:MM`, cần `day`, `openUntil` sau `openFrom`), `limit` (số nguyên 1–30), đều tuỳ chọn |
  | `get_menu`        | đúng một trong `placeId` (id dạng `p001`) và `placeIds` (mảng 1–12 id, không trùng). Ở 4.2 mỗi id phải là điểm đã chọn |
  | `get_travel_time` | `fromPlaceId` và `toPlaceId` (cả hai, id dạng `p001`), hoặc `placeIds` (mảng 2–12 id, không trùng). Ở 4.2 mỗi id phải là điểm đã chọn |
  | `get_weather`     | `day` (`YYYY-MM-DD`), tuỳ chọn                                                                  |
  | `compute_cost`    | `stops` (bắt buộc, mảng 0–24 phần tử); mỗi stop chỉ có `placeId` (điểm đã chọn) và `items`; mỗi item chỉ có `itemId` (món của điểm đó) và `quantity` (số nguyên 1–20, vắng là 1) |
  | `validate_plan`   | `stops` (bắt buộc, mảng 0–24 phần tử); mỗi stop chỉ có `placeId`, `start`, `end` (`HH:MM`) và `items`; item như `compute_cost`. Điểm hay món không có trong lựa chọn không phải lỗi tham số mà là vi phạm `unknown-place`, `unknown-item` của mục 4.5 |
- Mỗi kế hoạch: tối đa **12 lần gọi tool** và **90 giây** thời gian Agent, **tính chung** cho mọi lượt
  của kế hoạch (mốc tổng 120 giây của mỗi lượt bao ngoài). `/agent/schedule` tự sửa tối đa **2 vòng** khi
  `validate_plan` còn vi phạm.
- **Một kế hoạch** là mọi thứ từ một yêu cầu của người dùng tới một lịch: các lượt 4.1 (ra tin `question`
  hay `candidates`) rồi các lượt 4.2 xếp lịch từ tin `candidates` đó. Kế hoạch đầu tiên bắt đầu ở đầu
  cuộc. Một kế hoạch **mới**, với trọn 12 lần và 90 giây, bắt đầu ở lượt 4.1 đầu tiên sau một trong ba tin:
  `schedule`; `candidates` (một đề xuất mới thay đề xuất cũ, nên yêu cầu mới của người dùng mở kế hoạch
  mới); hoặc `question` có `limitReached` `true` (kế hoạch đã hết phần của lượt 4.1, "Lượt 4.1 không còn phần nào" bên dưới). Lượt 4.1
  sau một tin `question` khác vẫn thuộc kế hoạch đó, không có giới hạn mới. Lượt 4.2 luôn thuộc kế hoạch
  của tin `candidates` mới nhất, kể cả khi đã có lượt 4.1 của một kế hoạch mới sau tin đó mà chưa ra tin
  `candidates` nào; lượt 4.2 thứ hai (thứ ba, ...) từ cùng tin `candidates` tiếp tục kế hoạch đó, không
  có giới hạn mới.
- **Phần đã dùng** là tổng `toolCalls` và `seconds` ghi trên các tin Agent của kế hoạch: tin `question`,
  `candidates` (mục 4.1) và `schedule` (ScheduleReply, mục 3) đều ghi phần lượt tạo ra nó đã dùng; tin
  `error` cũng ghi phần lượt lỗi đã dùng (mục 4.1), nên lượt lỗi vẫn tính. Tin Agent trả lời một tin `selection` (lượt 4.2) thuộc kế hoạch của tin
  `candidates` mới nhất trước nó; mọi tin Agent khác thuộc kế hoạch của lượt 4.1 tạo ra nó. Lượt 4.1 cộng
  các tin của kế hoạch nó thuộc về (kế hoạch mới thì chưa có tin nào); lượt 4.2 cộng các tin của kế hoạch
  của tin `candidates` mới nhất. Lượt chạy với 12 trừ tổng `toolCalls` lần gọi tool và 90 trừ tổng
  `seconds` giây. Phần còn lại đã hết thì lượt đã chạm giới hạn ngay khi bắt đầu.
- **Phần của lượt 4.1.** Các lượt 4.1 của một kế hoạch dùng chung tối đa **7 lần gọi tool của lượt 4.1**
  và **65 giây**; kế hoạch luôn giữ lại ít nhất 5 lần gọi tool và 25 giây cho lượt 4.2 (3 lần server tự
  chạy khi mở lượt 4.2 và 2 lần cho `compute_cost`, `validate_plan`). Lượt 4.1 vì vậy chạy với 7 trừ phần
  các lượt 4.1 trước của kế hoạch đã dùng, và 65 trừ phần giây đó. Đủ 7 lần thì model được thêm một lượt
  không có tool để trả lời; đủ 7 lần tự nó **không** phải chạm giới hạn. Chỉ khi một lần gọi tool bị từ chối
  (model gọi quá phần còn lại trong cùng một lượt, hoặc vẫn trả lần gọi tool ở lượt không có tool) thì tin
  `candidates` có `limitReached` `true` và `warnings` có câu
  `Agent đã dùng hết 7 lượt gọi tool của bước đề xuất (5 lượt còn lại để xếp lịch) nên phải trả lời ngay; đây là các điểm đã có.`
  Server cấu hình thời gian kế hoạch khác 90 giây thì 65 và 25 giây đổi theo cùng tỉ lệ (13/18 và 5/18).
  Vì sao 65 và 25: một lần gọi model đo được ở `runs/dev` mất 9,9–33,3 giây, nên lượt 4.1 (lần gọi lập kế
  hoạch rồi vòng tool) cần nhiều hơn; lượt 4.2 mở bằng ba lần server tự chạy, gần như không tốn thời gian,
  nên 25 giây đủ cho một hay hai lần gọi model, và thiếu nữa thì lịch server tự xếp (bên dưới) thay cho
  `agent-failed`. Chia 7 và 5 lần gọi tool giữ nguyên: lượt 4.2 cần đúng 5 (3 lần server tự chạy,
  `compute_cost`, `validate_plan`).
- **Lượt 4.1 không còn phần nào.** Lượt 4.1 bắt đầu mà phần của lượt 4.1 (ở trên) còn lại không còn
  lần gọi tool nào, hoặc dưới 5 giây (1/18 thời gian kế hoạch), chẳng hạn sau nhiều lượt hỏi lại trong
  cùng kế hoạch: server không gọi model và không trả `agent-failed`, mà trả một tin `question` cố định có
  `questions` rỗng, `toolCalls` `0`, `limitReached` `true` và `text` đúng câu
  `Agent đã dùng hết lượt gọi tool và thời gian dành cho kế hoạch này nên chưa trả lời tiếp được. Bạn gửi lại yêu cầu chuyến đi (ngày, giờ, số người, mức chi mỗi người) để bắt đầu một kế hoạch mới nhé.`
  Tin đó kết thúc kế hoạch: tin tiếp theo của người dùng mở một kế hoạch mới, nên cuộc chat không bao
  giờ kẹt ở một kế hoạch đã hết.
- **Mọi** lần gọi tool trong lượt đều tính vào 12, dù model gọi hay server tự chạy (các lượt tìm của
  bước lập kế hoạch bên dưới). Số lần gọi tool lượt ghi lại (`tool_calls` trong dòng log của lượt, số
  lượt còn lại báo cho model) gồm cả các lần server tự chạy. Đủ 12 lần thì model trả lời ở một lượt
  cuối không có tool; lần gọi vượt giới hạn trong cùng một lượt được trả lỗi cho model, không chạy.
- **Chạm giới hạn lần gọi tool** nghĩa là một lần gọi bị từ chối: lần gọi vượt phần còn lại trong cùng một
  lượt, lần gọi tool model vẫn trả ở lượt không có tool (không chạy), hay một lần server tự chạy khi mở lượt
  4.2 mà không còn phần để chạy. Dùng đúng tới lần cuối rồi trả lời thì không phải chạm giới hạn:
  `limitReached` là `false` và `warnings` không có câu về lần gọi tool. Ở lượt không có tool, model vẫn được
  sửa lịch theo các vòng sửa (sửa không cần tool).
- **Mở lượt 4.2.** Tin đầu tiên của model chỉ có `request`, mã và tên các điểm đã chọn và điểm nào được
  ghim: không giờ mở, món, giá, phút đi đường hay giờ mưa. Những thứ đó chỉ tới model qua tool: trước lần
  gọi model đầu tiên, server tự chạy ba lần gọi tool thật, theo thứ tự `get_menu` với `placeIds` (mọi điểm
  đã chọn), `get_travel_time` với `placeIds`, `get_weather` (ngày đi), và đưa kết quả vào hội thoại thành
  lượt tool, như các lượt tìm của bước lập kế hoạch bên dưới. Ba lần đó **tính** vào 12 lần gọi tool của
  kế hoạch, nên khi các lượt 4.1 đã dùng hết phần 7 lần của chúng, model còn 2 lần cho `compute_cost`,
  `validate_plan` (khi chúng chưa gọi tool nào: 9 lần, cho cả gọi thêm và các vòng sửa). Phần còn lại ít hơn 3 lần thì server chỉ chạy các lần đầu theo thứ tự trên cho tới
  khi hết; không còn lần nào thì model trả lời ngay ở lượt cuối không có tool. Chỉ chọn một điểm thì
  server không chạy `get_travel_time` (nó cần 2–12 điểm và sẽ chỉ trả lỗi), nên chỉ có `get_menu` và
  `get_weather`. Prompt hệ thống của lượt nêu đúng các tool server đã chạy, theo thứ tự (dạng
  `Server đã gọi sẵn get_menu, get_weather`), và đúng số lần gọi tool model còn lại sau chúng (dạng
  `còn <n> lần gọi tool`); không chạy lần nào thì nói vậy. Sau các lượt tool server tự chạy là **một tin
  `user`** cố định, `Kết quả các lần gọi tool server chạy sẵn ở trên. Hãy xếp lịch.`: lần gọi tool do server
  tạo không có chữ ký của model, và endpoint OpenAI-compat của Gemini trả `400` khi lượt hiện tại (sau tin
  `user` cuối) có lần gọi tool như vậy, nên không có tin này thì mọi lượt 4.2 trên Gemini thành
  `agent-unavailable`. Tin này không mang dữ liệu nào. Không chạy lần nào thì không có tin này.
- Chạm giới hạn ở 4.2 (một lần gọi tool bị từ chối, hết thời gian hay hết vòng sửa) mà đã có bản lịch: tin
  `schedule` với bản tốt nhất (ít vi phạm nhất), `limitReached` là `true` và `warnings` ghi giới hạn đã chạm. Chạm giới hạn ở 4.1: tin `candidates` với `limitReached`
  `true` (mục 4.1).
- **Lịch server tự xếp.** Lượt 4.2 bắt đầu mà phần kế hoạch còn lại quá ít để gọi model (không còn lần gọi
  tool nào, hoặc dưới 5 giây, tức 1/18 thời gian kế hoạch), hoặc chạm giới hạn hay dùng hết lần gọi tool mà
  chưa có bản lịch nào (kể cả khi lượt cuối sau khi hết lượt gọi tool vẫn sai định dạng): server không trả `agent-failed` mà tự
  xếp lịch bằng code từ các điểm đã chọn, không gọi model. Các điểm ghim trước, rồi các điểm còn lại, theo
  thứ tự `placeIds`; mỗi điểm vào giờ sớm nhất (bước 5 phút) sau điểm trước cộng phút đi xe máy, nằm trọn
  trong khung giờ chuyến đi và một khung giờ mở cửa ngày đi, không chạm giờ mưa trên 60% nếu ngoài trời, ở
  lại `typical_duration_min` phút; mỗi người một phần món rẻ nhất của điểm. Điểm không xếp vừa, hay làm
  tiền mỗi người hoặc cả nhóm vượt mức, thì bỏ. Lịch đó qua bộ luật 4.5 như mọi lịch và là tin `schedule`
  với `limitReached` `true`, `warnings` có câu
  `Kế hoạch không còn đủ lượt gọi tool hay thời gian (12 lần, 90 giây) cho Agent; đây là lịch server tự xếp từ các điểm bạn chọn.`
  Không xếp được điểm nào thì `stops` rỗng (`complete` vẫn theo luật 4.5). Sai định dạng hai lần khi chưa
  chạm giới hạn vẫn là `agent-failed`.
- **Quy trình trong prompt.** Prompt hệ thống của cả ba lần gọi không chỉ liệt kê luật mà nêu **các bước
  làm theo thứ tự**, để một ngày đi hợp lý là việc model làm từ đầu chứ không phải thứ bị bắt lỗi về sau:
  - _Bước lập kế hoạch_ (bên dưới): xác định bữa trưa, bữa tối nằm trong khung giờ (mục 4.5 "Ngày đi hợp
    lý"); có bữa thì dành một lượt tìm cho `restaurant` hoặc `street_food`; các lượt còn lại mỗi lượt một
    loại khác nhau hợp sở thích; khung giờ kéo dài sau 18:00 thì có một loại mở buổi tối.
  - _Lượt 4.1_: (1) rút `request`, thiếu thì hỏi; (2) tính số điểm cần theo độ dài khung giờ (`<m>` của
    mục 4.1); (3) tìm điểm; (4) chọn đủ điểm ăn cho từng bữa (ít nhất 2 điểm `restaurant`/`street_food`
    mỗi bữa), các điểm còn lại hợp sở thích, không quá 3 điểm cùng loại, ưu tiên các điểm gần nhau, có
    điểm mở tới cuối khung giờ; (5) chấm điểm và viết lý do; (6) trả JSON.
  - _Lượt 4.2_: (1) đọc dữ liệu server đã gọi sẵn, kể cả `category` của từng điểm; (2) đặt bữa ăn trước,
    vào đúng khung bữa, ở điểm có món `food`, **mỗi bữa chỉ một điểm ăn** (các điểm ăn còn lại là phương
    án thay thế, không cần dùng hết), điểm ăn chỉ đứng ở giờ bữa chứ không đứng giữa buổi, và bữa nào
    vướng giờ một điểm khác thì dời điểm kia chứ không bỏ bữa; (3) xếp tuyến theo `shortestOrder` của
    `get_travel_time`, chỉ đổi thứ tự khi giờ mở cửa hay bữa ăn buộc phải đổi; (4) lấp kín khung giờ từ
    giờ bắt đầu tới giờ kết thúc, mỗi điểm ở khoảng `typicalDurationMin`, xen kẽ điểm ăn uống với điểm
    tham quan, vui chơi chứ không xếp hai điểm ăn hay hai quán cà phê liền nhau; (5) chọn món sao cho
    tổng tiền mỗi người từ 80% tới 100% mức chi, bằng món đặc trưng hơn ở các điểm đã có chứ không thêm
    bữa; (6) gọi `validate_plan`, sửa hết `violations` và những `advice` sửa được (`meal-missing` và
    `eating-in-a-row` trước, kể cả khi sửa xong lịch trống giờ hơn hay tiêu ít hơn), rồi mới trả lời.

    Prompt của 4.2 cũng nêu **thứ tự ưu tiên** khi các mục tiêu vướng nhau: luật 4.5; đủ bữa và mỗi bữa
    một điểm ăn; không ăn uống dồn; tuyến ngắn; kín giờ; tiêu gần mức chi. Lấp giờ hay tiêu cho đủ tiền
    không bao giờ là lý do để thêm một điểm ăn uống liền sau một điểm ăn uống khác: khi đó để trống giờ
    hoặc tiêu ít hơn.

  Prompt là chỉ dẫn, không phải bảo đảm: bộ luật 4.5 vẫn chạy trên mọi bản lịch, và bước kiểm "Ngày đi hợp
  lý" báo những gì model còn bỏ sót.
- Luật của mục 4.5 luôn chạy lần cuối ở server trên lịch trả về, dù model đã gọi `validate_plan` hay chưa.
- Trả lời sai định dạng được nhắc lại 1 lần, kể cả ở lượt cuối sau khi hết lượt gọi tool; sai lần nữa
  thì tin `error` với `agent-failed` (mục 2).

**Bước lập kế hoạch** (chỉ `/agent/suggest`, có thể tắt ở server; câu trả lời và lỗi không đổi):

- Trước vòng tool, server gọi model 1 lần không có tool, dùng tối đa 3/5 thời gian còn lại của lượt (39
  giây khi lượt có trọn 65 giây, hơn lần gọi model chậm nhất đo được, 33,3 giây), để một câu trả lời chậm
  không làm bỏ bước này; vòng tool có phần còn lại. Trả sai định dạng thì nhắc lại 1 lần trong cùng thời
  gian đó. Kế hoạch là một câu hỏi (trả `question` ngay, có `questions` như mục 4.1)
  hoặc tối đa 4 lượt tìm.
- Server tự chạy các lượt tìm đó; lượt nào được dưới 3 điểm thì tìm rộng lại 1 lần, bỏ quận và sở thích.
  Mỗi lần server chạy là một lần gọi `search_places` và **tính** vào 12 lần gọi tool của lượt (lượt
  được tìm rộng lại tính 2 lần), nên vòng tool của model chỉ còn phần còn lại: 7 (phần của lượt 4.1) trừ
  số lần đó. Server không chạy lượt tìm (hay lượt tìm rộng lại) nào vượt phần đó.
- Trong lượt đó, điểm có vé vượt `budgetPerPersonVnd` bị bỏ khỏi kết quả `search_places`.
- Model gọi lại một tool với cùng tham số thì nhận lại kết quả đã có, không chạy lại, nhưng **vẫn tính**
  là một lần gọi. Kết quả lỗi không được dùng lại.
- Kế hoạch không dùng được hoặc quá thời gian: server chạy vòng tool như khi không có bước này.

### 4.5 Luật kiểm tra lịch

| Mã luật                 | Vi phạm khi                                                                                                 |
| ----------------------- | ----------------------------------------------------------------------------------------------------------- |
| `unknown-place`         | model xếp một điểm không có trong `placeIds` hoặc trong dữ liệu. Điểm đó bị bỏ khỏi `stops`                  |
| `unknown-item`          | model chọn một món không thuộc điểm đó. Món đó bị bỏ khỏi `items`                                             |
| `outside-trip-window`   | điểm bắt đầu trước `request.start`, kết thúc sau `request.end`, hoặc `end` không sau `start`                 |
| `overlap`               | điểm bắt đầu trước khi điểm trước kết thúc (chạm nhau thì được)                                              |
| `outside-opening-hours` | khoảng `start`–`end` của điểm không nằm trọn trong một khung mở cửa của ngày đó (`opening_hours`, khung qua nửa đêm như `["17:00","26:00"]` tính tới 02:00 hôm sau). Điểm vắt qua giờ nghỉ trưa (vd `10:00`–`14:00` khi mở `07:00`–`11:30` và `13:30`–`17:00`) không nằm trọn trong khung nào nên là vi phạm |
| `travel-too-long`       | khoảng trống giữa hai điểm liền nhau ngắn hơn `travel_times.minutes`. Bằng đúng thì được. `travel_times` không có số phút từ điểm trước tới điểm này (không biết đường đi) cũng là vi phạm này, trừ khi điểm đã là `overlap` (không có khoảng trống nào để đi). Cùng một điểm hai lần liền nhau là 0 phút |
| `rain-outdoor`          | điểm ngoài trời (`indoor_outdoor` = `outdoor`) mà trong khoảng `start`–`end` có giờ khả năng mưa **trên 60%**. Chỉ xét khi `day` nằm trong 7 ngày dự báo kể từ hôm nay (giờ Việt Nam) và server có dự báo. Không có dự báo (ngày ngoài 7 ngày, hoặc nguồn thời tiết lỗi) thì không có vi phạm này, nhưng mỗi điểm ngoài trời có một cảnh báo `rain-unchecked` (RuleWarning, mục 3) với `placeId` là điểm đó; điểm trong nhà thì không. Nguồn không có số theo giờ thì dùng số cao nhất của ngày cho mọi giờ |
| `over-budget`           | `cost.perPersonVnd` lớn hơn `cost.budgetPerPersonVnd` (mức mỗi người hiệu lực, mục 3). Bằng thì được          |
| `over-group-budget`     | request có `groupBudgetVnd` và `cost.totalVnd` lớn hơn nó. Bằng thì được                                      |
| `no-item`               | chỉ lúc lưu lịch (`POST`/`PUT /itineraries`): một điểm dừng có `items` thiếu hay rỗng (`docs/contract/itineraries.md` mục 3.2 "Món ở mỗi điểm"). Lịch Agent dựng không có vi phạm này: xem "Món ở mỗi điểm" dưới bảng |
| `pinned-missing`        | `/agent/schedule`: một id trong `pinnedIds` của request không có trong `stops`. `placeId` là điểm đó. Lưu lịch (`POST`/`PUT /itineraries`) có `conversationId` cũng chạy luật này với `pinnedIds` của tin `selection` gần nhất của cuộc chat (`docs/contract/itineraries.md` mục 3.2 "Điểm đã ghim") |

Thứ tự trong `violations`: theo thứ tự các điểm trong lịch, luật gắn với điểm trước (`rain-outdoor` sau
`travel-too-long`); rồi `over-budget`, `over-group-budget`; cuối cùng `pinned-missing` theo thứ tự trong
`pinnedIds`. Thứ tự trong `ruleWarnings`: theo thứ tự các điểm trong lịch, rồi `public-holiday` (bên dưới).

**Ngày lễ.** `request.day` là ngày lễ toàn quốc của Việt Nam (Nager.Date, như `holiday` của
`docs/contract/weather.md`, với mọi ngày trong năm, không chỉ 14 ngày dự báo) thì lịch có một cảnh báo
`public-holiday` (RuleWarning, mục 3), không có `placeId`, cuối `ruleWarnings`: "Ngày dd/mm là ngày lễ (<tên>): nhiều
nơi đông hơn, giờ mở có thể khác." Không phải vi phạm: không đổi `complete`, không gửi lại cho Agent sửa. Prompt hệ
thống của 4.1 và 4.2 dặn Agent: `get_weather` có `holiday` thì nói điều đó trong `text` và ưu tiên điểm mà giờ mở cửa
không đáng ngờ. Lịch đã lưu có cùng cảnh báo (`docs/contract/itineraries.md` mục 3.2 "Ngày lễ").

**Món ở mỗi điểm.** Một điểm dừng của lịch Agent (câu trả lời cuối, `validate_plan`, lịch server tự xếp) mà model
không chọn món nào thì server thêm **một món rẻ nhất** của điểm đó trong `menu_items` (giá bằng nhau thì món
đứng trước trong dữ liệu), `quantity` 1, **trước** khi chạy bộ luật, nên tiền của món đó tính vào `cost` và
`over-budget` như mọi món. Món do code chọn từ dữ liệu, không phải model. Như vậy mọi lịch Agent dựng đều lưu được
mà không vướng `no-item`.

**Ngày đi hợp lý (gợi ý, không chặn).** Một lịch qua hết bảng luật trên vẫn có thể không hợp lý: nhịn bữa
tối, hết lịch giữa buổi chiều, đi vòng. Sau bộ luật, code kiểm thêm các điều dưới đây trên mọi bản lịch Agent
dựng (câu trả lời cuối, `validate_plan`, lịch server tự xếp) có ít nhất một điểm. Kết quả là `advice`
(ScheduleReply, mục 3), **không phải vi phạm**: không đổi `complete`, không chặn lưu, không tự mở vòng sửa và
không tính vào `violationsBlocked`. Agent nhận `advice` trong kết quả `validate_plan` và trong lời nhắc của
vòng sửa (khi có vi phạm), và prompt của 4.2 dặn nó sửa những gì sửa được trước khi trả lời (4.4 "Quy trình
trong prompt"); phần còn lại ở bản lịch trả về nằm trong `advice` để web hiện cho người dùng. Lưu lịch
(`docs/contract/itineraries.md`) không chạy bước kiểm này.

**Bữa trưa** có trong chuyến khi `request.start` không sau 11:30 và `request.end` không trước 13:00; khung
bữa là 11:00–13:30. **Bữa tối** có khi `start` không sau 18:30 và `end` không trước 20:00; khung bữa là
18:00–20:30.

| Mã gợi ý           | Gợi ý khi                                                                                                   | `message`                                                                                             |
| ------------------ | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `meal-missing`     | chuyến có một bữa mà không điểm nào trong lịch vừa có ít nhất một món `kind` `food` vừa nằm trong khung bữa đó ít nhất 20 phút. Mỗi bữa thiếu một gợi ý, bữa trưa trước; không có `placeId`. `<tên>` là tối đa 3 điểm trong `placeIds` chưa có trong lịch, có món `food` và mở ít nhất 30 phút liền trong khung bữa (tính trong khung giờ chuyến đi): điểm ăn (`restaurant`, `street_food`) trước, rồi tới các điểm loại khác, mỗi nhóm theo thứ tự `placeIds` | `Lịch chưa có bữa trưa (khoảng 11:00–13:30). Điểm chưa dùng có món ăn mở giờ đó: <tên>, <tên>.`; không có điểm nào như vậy: `Lịch chưa có bữa trưa (khoảng 11:00–13:30): các điểm đã chọn không còn điểm nào có món ăn mở giờ đó.` Bữa tối: `bữa tối (khoảng 18:00–20:30)` |
| `eating-in-a-row`  | lịch dồn các điểm ăn uống, theo thứ tự các điểm trong lịch; `placeId` là điểm sau của cặp. (a) Hai **điểm ăn** (loại `restaurant` hoặc `street_food`, như mục 4.1) quá gần nhau: trong các điểm ăn của lịch, một điểm bắt đầu khi điểm ăn trước nó kết thúc chưa được 120 phút (`<n>` là số phút đó), dù giữa hai điểm có điểm khác hay không. (b) Hai **quán cà phê** (loại `cafe`) đứng liền nhau trong lịch. Điểm ăn rồi tới quán cà phê (hay ngược lại) thì không phải dồn | `<tên> và <tên> là hai điểm ăn chỉ cách nhau <n> phút: mỗi bữa một điểm ăn là đủ, bỏ một điểm hoặc dời sang bữa khác.`; `<tên> và <tên> là hai quán cà phê liền nhau: xen một điểm khác loại vào giữa hoặc bỏ một quán.` |
| `idle-gap`         | lịch để trống hơn 60 phút, theo thứ tự: điểm đầu bắt đầu sau `request.start` hơn 60 phút (không có `placeId`); giữa hai điểm liền nhau, khoảng trống trừ số phút đi xe máy (không biết thì 0) còn hơn 60 phút (`placeId` là điểm sau); điểm kết thúc muộn nhất xong trước `request.end` hơn 60 phút (không có `placeId`) | `Lịch bắt đầu lúc <HH:MM>, sau giờ bắt đầu chuyến đi <start> tới <n> phút.`; `Từ <HH:MM> tới <HH:MM> lịch trống <n> phút ngoài <m> phút đi xe.`; `Lịch kết thúc lúc <HH:MM>, còn trống <n> phút tới giờ kết thúc chuyến đi <end>.` |
| `long-stay`        | một điểm ở lâu hơn hai lần `typical_duration_min` của nó (lấp giờ bằng cách ngồi lì một chỗ). `placeId` là điểm đó | `Ở <tên> <n> phút, hơn gấp đôi thời gian thường ở đó (<m> phút).`                                     |
| `route-detour`     | lịch có 3–12 điểm, dữ liệu biết phút đi giữa mọi cặp, và tổng phút đi xe theo thứ tự của lịch dài hơn thứ tự ngắn nhất qua đúng các điểm đó ít nhất 10 phút và ít nhất 20% (ít hơn thế là chênh lệch không đáng đổi tuyến). Thứ tự ngắn nhất tính như `shortestOrder` (4.4), không xét giờ mở cửa; không có `placeId` | `Thứ tự hiện tại đi xe tổng <n> phút; thứ tự <tên> → <tên> → <tên> chỉ <m> phút, nếu giờ mở cửa và bữa ăn cho phép.` |
| `budget-underused` | `cost.perPersonVnd` dưới 80% mức mỗi người hiệu lực (mục 3; có `groupBudgetVnd` thì không quá `groupBudgetVnd` chia `people`, làm tròn xuống). Mức đó là 0 thì không có gợi ý; không có `placeId` | `Mỗi người mới chi <x> trên mức <y>: còn chọn được món đặc trưng hơn hoặc thêm điểm tham quan, vui chơi; không thêm bữa ăn chỉ để tiêu cho đủ.` |

Thứ tự trong `advice`: theo thứ tự các dòng của bảng. Số phút và số tiền trong `message` do code tính từ
`travel_times`, `menu_items` và giờ trong bản lịch, không phải model.

Các gợi ý không ngang hàng: `meal-missing` và `eating-in-a-row` đi trước `idle-gap` và
`budget-underused`. Sửa một gợi ý đứng sau bằng cách tạo ra một gợi ý đứng trước (thêm quán liền nhau cho
kín giờ hay cho đủ tiền) là sửa sai; prompt của 4.2 dặn Agent như vậy (4.4 "Quy trình trong prompt").

### 4.6 `GET /agent/conversations` — các cuộc chat của tôi (cần đăng nhập)

`200`:

```json
{
  "conversations": [
    {
      "id": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
      "title": "Mai 5/12 đi 4 người, 9h tới 21h, mỗi người 500k, thích bảo tàng với cà phê",
      "updatedAt": "2026-12-05T02:14:09.512Z"
    }
  ]
}
```

- Chỉ cuộc của người gọi, tối đa **50**, `updatedAt` (thời điểm tin mới nhất, UTC, RFC 3339 có mili
  giây) giảm dần. Chưa có cuộc nào thì mảng rỗng.

### 4.7 `GET /agent/conversations/{id}` — một cuộc chat (cần đăng nhập)

`200`:

```json
{
  "id": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "title": "Mai đi 4 người",
  "messages": [
    { "role": "user", "kind": "text", "text": "Mai đi 4 người", "payload": null, "createdAt": "2026-12-05T02:13:40.101Z" },
    {
      "role": "assistant",
      "kind": "question",
      "text": "Bạn đi mấy giờ và mỗi người chi khoảng bao nhiêu?",
      "payload": { "questions": [] },
      "createdAt": "2026-12-05T02:13:52.870Z"
    },
    {
      "role": "user",
      "kind": "answers",
      "text": "Bạn đi mấy giờ?: 9h tới 21h",
      "payload": [{ "question": "Bạn đi mấy giờ?", "answer": "9h tới 21h" }],
      "createdAt": "2026-12-05T02:14:09.512Z"
    }
  ]
}
```

- `messages` theo thứ tự đã gửi. `text` là đúng chữ đã gửi cho model (với `answers` là chuỗi của 4.3;
  `selection` không gửi cho model, `text` của nó theo mẫu ở dưới).
  Tin Agent có `text` rỗng được lưu là "Agent đã trả lời.".
- Mỗi tin có `id`: số nguyên dương, tin gửi sau có `id` lớn hơn (không liền nhau, dùng chung cho mọi
  cuộc). Và `contextTokens`: số nguyên ≥ 0 như `context.tokens` của 4.1 ở lượt tạo ra tin Agent đó,
  `null` với tin người dùng, tin `schedule`, `error`, hoặc khi gateway không báo `usage`. (Ví dụ trên
  lược hai trường này.)
- `kind` và `payload`:

| `role`      | `kind`       | `payload`                                                      |
| ----------- | ------------ | -------------------------------------------------------------- |
| `user`      | `text`       | `null`                                                         |
| `user`      | `answers`    | mảng `{ "question", "answer" }` như `answers` của 4.1          |
| `user`      | `selection`  | `{ "placeIds", "pinnedIds", "droppedIds" }` của request 4.2 (hai mảng sau là `[]` khi request không gửi) |
| `assistant` | `question`   | `{ "questions": [...], "toolCalls", "seconds" }`: các Question (mục 3) của câu trả lời và phần giới hạn lượt đã dùng (4.1); thêm `"limitReached": true` ở tin kết thúc kế hoạch (4.4) |
| `assistant` | `candidates` | `{ "request", "candidates", "warnings", "limitReached", "toolCalls", "seconds" }` của câu trả lời 4.1, thêm `tripId` khi lượt có nhóm |
| `assistant` | `schedule`   | một ScheduleReply (mục 3), có `toolCalls`, `seconds`, `repairRounds` và `violationsBlocked` của lượt |
| `assistant` | `error`      | `{ "type", "status", "toolCalls", "seconds", "repairRounds", "violationsBlocked" }`: slug và status của problem (mục 2) mà lượt chạy nền của 4.1 hoặc 4.2 gặp, phần giới hạn lượt đó đã dùng (4.1), và các vòng sửa cùng vi phạm đã chặn trước khi lỗi như ScheduleReply (mục 3; lượt 4.1 và lượt quá 120 giây ghi `0`, `[]`; tin cũ đọc là `0`, `[]`). `text` là một câu tiếng Việt cho người dùng |

- `text` của `selection` do server viết theo mẫu cố định, để client cũng dựng được đúng chữ đó:
  `Xếp lịch với <n> điểm: <tên>, <tên>.` với `<n>` là số phần tử của `placeIds` và tên lấy từ database
  theo thứ tự `placeIds`, cách nhau `, `, mỗi tên cắt còn 60 ký tự. Quá 5 điểm thì chỉ ghi 5 tên đầu
  rồi ` và <n − 5> điểm khác` trước dấu chấm. Sau đó ` Ghim <k> điểm.` nếu `pinnedIds` có `k ≥ 1` phần tử, và
  ` Bỏ <m> điểm.` nếu `droppedIds` có `m ≥ 1` phần tử. Ví dụ:

```json
{
  "id": 1050,
  "role": "user",
  "kind": "selection",
  "text": "Xếp lịch với 7 điểm: Bảo tàng Chứng tích Chiến tranh, Bánh mì Huỳnh Hoa, Cà phê Vợt Cheo Leo, Bảo tàng Lực lượng Vũ trang miền Đông Nam Bộ, Bảo tàng Lịch sử Thành phố Hồ Chí Minh và 2 điểm khác. Ghim 1 điểm. Bỏ 3 điểm.",
  "payload": {
    "placeIds": ["p001", "p091", "p126", "p010", "p002", "p145", "p150"],
    "pinnedIds": ["p091"],
    "droppedIds": ["p047", "p060", "p071"]
  },
  "contextTokens": null,
  "createdAt": "2026-12-05T02:16:01.440Z"
}
```

- `kind` có thể thêm giá trị mới trong version 1; client bỏ qua tin có `kind` lạ.
- Cuộc dài nhất vài chục tin nên không phân trang.

### 4.8 Nhận câu trả lời qua Supabase Realtime

Server không đẩy gì qua HTTP. Client nghe bảng `public.agent_messages` qua Supabase Realtime bằng
`NEXT_PUBLIC_SUPABASE_URL`, `NEXT_PUBLIC_SUPABASE_ANON_KEY` và **access token của người dùng**: RLS
chỉ gửi tin của cuộc người đó sở hữu. Không có token thì kênh vẫn `SUBSCRIBED` nhưng không nhận gì.

- Kênh: `postgres_changes`, `event: "INSERT"`, `schema: "public"`, `table: "agent_messages"`,
  `filter: "conversation_id=eq.<conversationId>"`.
- Dòng nhận được (`payload.new`), tên cột **snake_case**, khác JSON của 4.7:

```json
{
  "id": 1043,
  "conversation_id": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "role": "assistant",
  "kind": "question",
  "text": "Bạn đi mấy giờ?",
  "payload": { "questions": [] },
  "context_tokens": 3120,
  "created_at": "2026-12-07T07:45:00.123456+00:00"
}
```

- `created_at` theo định dạng của Postgres: có thể có micro giây và offset `+00:00` thay cho `Z`.
  Cột lạ thì bỏ qua; dòng sai hình thì bỏ, không làm hỏng cả cuộc trò chuyện.
- Áp dụng như nhau cho `202` của 4.1 và 4.2: `messageId` là tin người dùng (`text`, `answers` hoặc
  `selection`) vừa lưu.
- Thứ tự client làm sau `202`: subscribe cuộc đó, đợi `SUBSCRIBED`, rồi gọi 4.7 để bắt tin có thể đã
  tới trước khi kênh sẵn sàng. Tin đến từ các nguồn được khử trùng bằng `id`. Tin Agent đầu tiên có
  `id > messageId` kết thúc lượt. Kết nối lại sau khi mất mạng thì gọi 4.7 lần nữa.
- **Trong lúc chờ, client gọi lại 4.7 định kỳ** (khoảng mỗi 4 giây) cho tới khi có tin Agent hoặc hết
  130 giây. `SUBSCRIBED` không bảo đảm Supabase đã bắt đầu theo dõi bảng: với một cuộc vừa tạo, tin
  Agent tới nhanh có thể lỡ event, và lần gọi sau `SUBSCRIBED` có thể sớm hơn tin đó.
- Event chỉ là tín hiệu; database (4.7) là nguồn đúng.

### 4.9 Những gì rời server tới model

Mỗi request tới gateway (`POST {LLM_GATEWAY_BASE_URL}/chat/completions`) chỉ mang hai loại nội dung:
chữ không phải kết quả tool, và kết quả tool.

**Chữ không phải kết quả tool** chỉ gồm:

- prompt hệ thống của lượt (4.1, 4.2 hoặc bước lập kế hoạch của 4.4): các bước làm và luật cố định (4.4
  "Quy trình trong prompt"), ngày hôm nay, giới hạn của lượt; ở 4.2 thêm tên các tool server đã chạy sẵn và số lần gọi tool còn lại. Không có dữ liệu
  điểm nào;
- các dòng `messages` của request 4.1 đúng như người dùng gõ (và các câu Agent đã trả lời mà client gửi
  lại);
- yêu cầu chuyến đi: ở 4.2 là tin mở đầu với `request` (ngày, giờ đi, `people`, mức chi mỗi người,
  `interests`, `groupBudgetVnd`, `memberCapsVnd`) cùng mã, tên các điểm đã chọn và điểm nào được ghim; ở
  4.1 có nhóm là câu báo `people`, `groupBudgetVnd` và `memberCapsVnd` của nhóm; ở bước lập kế hoạch là
  `request` đã kiểm. Số người, tổng và các cap chỉ là con số, không kèm tên, email hay id thành viên;
- câu nhắc của server: ghi chú tiến độ (lượt tìm nào ra bao nhiêu điểm, còn bao nhiêu lần gọi tool và
  giây), nhắc sai định dạng, báo hết lượt gọi tool, và ở vòng sửa của 4.2 danh sách vi phạm của bộ luật
  4.5 trên chính bản lịch model vừa trả, kèm các gợi ý "Ngày đi hợp lý" (4.5) của bản đó nếu có. Câu của
  một vi phạm hay gợi ý có thể nêu tên điểm, giờ trong bản lịch đó, phút đi xe máy giữa hai điểm của nó,
  khả năng mưa của một giờ trong đó, số tiền đã chi hay số tiền vượt; ngoài vòng sửa không câu nhắc nào
  mang dữ liệu điểm;
- ở vòng tool của 4.1, câu báo bài đăng của du khách (khi có): `placeId` → số bài trong 100 bài mới nhất của
  feed (`docs/contract/posts.md`) gắn điểm đó, tối đa 10 điểm, nhiều trước. **Bài `promo` không bao giờ được
  đếm** (lọc ở `agent::tools::traveller_posts`), và chữ, ảnh hay tác giả của bài không bao giờ tới model: chỉ
  mã điểm và con số. Không đọc được feed thì không có câu báo, lượt vẫn chạy.

Mỗi request có **đúng một** tin `system`, là tin đầu tiên: prompt hệ thống của lượt, rồi (lượt có nhóm, ở 4.1
và ở bước lập kế hoạch) câu báo nhóm, rồi (ở 4.1, khi có) câu báo bài đăng của du khách, cách nhau một dòng
trống. Endpoint OpenAI-compatible của Gemini chỉ giữ
một tin `system`: lần chạy nhóm ngày 15 Dec 2026 gửi hai tin, bước lập kế hoạch chỉ còn 159 token đầu vào
(mất prompt) và model trả sai định dạng hai lần, nên lượt nhóm thành câu hỏi.

**Dữ liệu điểm** (giờ mở cửa, món, giá, phút đi đường, thời tiết) chỉ tới model qua **kết quả tool** của
4.4, kể cả các lần gọi server tự chạy (lượt tìm của bước lập kế hoạch, ba lần gọi khi mở lượt 4.2), và
lời vi phạm của vòng sửa nói trên. Hồ sơ chỉ tới model qua `get_profile` (`interests`, `visitedPlaceIds`).

**Agent CLI (`turn` `eval`, `apps/api/src/bin/agent_eval.rs`)** chạy theo kiến trúc dự phòng của brief
(mục 5): code gọi tool theo thứ tự cố định, model chỉ xếp hạng. Tin của người dùng là mã sở thích, số
ngày, khung giờ, mức chi mỗi người và **kết quả của các lần `search_places`** của request đó, tối đa **30**
điểm, mỗi điểm một dòng (mã, tên, loại, quận, trong nhà/ngoài trời, mã sở thích, giá món rẻ nhất), không
bao giờ cả 150 điểm. `search_places` của CLI chỉ trả điểm đủ điều kiện ứng viên, mở cửa ngày đó trong
khung giờ, có món rẻ nhất không quá mức chi mỗi người của request, xếp theo số sở thích chung với các
thành viên (lấy từ request, như phiên, không từ tham số), nhiều trước; tối đa 30 điểm mỗi lần gọi. Tham
số ghi vào tool log vẫn chỉ là `date` của `eval/README.md`.

Không bao giờ có: tên hiển thị, email, số điện thoại, id người dùng (`sub` của token), claim nào khác của
token, id cuộc chat, tên hay email thành viên nhóm. Server không đọc tên hay email để gửi; chỉ chữ người
dùng tự gõ vào 4.1 mới tới model nguyên văn. Test: `s4_9_*` trong `apps/api/tests/agent_contract.rs`
ghi lại mọi request mà model giả nhận được qua cả hai lượt (kể cả bước lập kế hoạch và một vòng sửa) và
kiểm không có tên, email hay id nào của người gọi.

**Nhật ký prompt (tuỳ chọn, mặc định tắt)**: biến môi trường `AGENT_PROMPT_LOG` của api là đường dẫn
một file. Khi đặt, mỗi request gửi tới model được **nối thêm** vào file đó thành **một dòng JSON**, để người
kiểm tra tự đọc những gì đã rời server:

```json
{
  "at": "2026-12-14T03:15:00.123Z",
  "turn": "suggest",
  "conversationId": "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
  "toolChoice": "auto",
  "tools": ["get_profile", "search_places", "get_menu", "get_travel_time", "get_weather"],
  "messages": [{ "role": "system", "content": "..." }, { "role": "user", "content": "Mai đi bảo tàng" }]
}
```

- `turn`: `suggest` (4.1, cả bước lập kế hoạch), `schedule` (4.2), `eval` (Agent CLI; `conversationId` khi
  đó là `id` của request trong file eval). `conversationId` là cuộc của 4.1/4.2, để đối chiếu với 4.7; nó
  chỉ nằm trong file này, không có trong request tới model.
- `messages` là đúng mảng `messages` gateway nhận (cùng hàm dựng body); `tools` là tên các tool được khai.
- Không bao giờ ghi API key, header, URL hay tên model của gateway.
- Không đặt (hoặc để trống) thì không ghi gì: đó là mặc định ở mọi nơi (local, CI, Render). Ghi file thất
  bại chỉ được log cảnh báo, lượt vẫn chạy. File lớn dần, không tự xoay vòng: chỉ bật khi cần kiểm tra.

### 4.10 Trace của một lượt

Mỗi lượt 4.1 hay 4.2 chạy nền có một **`runId`** (UUID) do server tạo khi lượt bắt đầu. Không response nào của
4.1–4.9 đổi, và trace không tới model.

**Log.** Mọi dòng log của api trong lượt (từng `model call`, dòng `agent run` cuối lượt, cảnh báo lưu tin) nằm
trong span `agent_turn` có `run_id`, `conversation_id` và `turn` (`suggest`, `schedule`), nên một `run_id` tìm
ra mọi dòng của lượt đó. Lượt quá `agent_turn_timeout` (4.1) vẫn có một dòng `agent run` với
`outcome=timeout`. Log không bao giờ có tên, email hay chữ người dùng gõ.

**Bảng `agent_runs`.** Sau khi tin Agent kết thúc lượt đã lưu (4.7), server ghi một dòng: `runId`, cuộc, người
gọi, `turn`, `messageId` của tin đó (`null` khi tin không lưu được), `startedAt`, `elapsedMs`, `outcome`, tên
model của gateway, tổng `toolCalls`, `modelCalls`, `repairRounds`, `promptTokens`, `completionTokens`, và
`steps`. Ghi lỗi chỉ được log cảnh báo: lượt và tin không bị ảnh hưởng. Lượt quá `agent_turn_timeout` ghi các
bước đã có tới lúc đó với `outcome` `timeout`. Chỉ api đọc và ghi bảng này (RLS bật, không policy nào); admin
đọc qua `docs/contract/admin.md` 5.13, 5.14.

`outcome`: như dòng `agent run`: `question`, `candidates` (4.1); `complete`, `draft` (4.2); `agent-unavailable`,
`agent-failed`, `store-error`, `timeout`.

**Bước** (`steps`, theo `seq` từ 0), mỗi bước `{ seq, kind, name, startMs, durationMs, ok, detail }`, `startMs`
tính từ đầu lượt:

| `kind`      | Khi nào                                                                 | `name`            | `ok`                                                                 | `detail`                                                                   |
| ----------- | ----------------------------------------------------------------------- | ----------------- | -------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `model`     | mỗi request tới gateway (cả bước lập kế hoạch, vòng sửa)               | `model call`      | gateway trả một câu trả lời trước hạn                                | `outcome` (`tool-calls`, `text`, `error`, `deadline`), `promptTokens`, `completionTokens` (số hoặc `null`) |
| `tool`      | mỗi lần gọi tool tính vào 12 (4.4): của model, server tự chạy, trả lại từ cache, bị từ chối | tên tool | **cấu trúc đúng**: tham số là một JSON object và qua bước kiểm tham số của 4.4 | `seeded` (server tự chạy), `cached` (trả lại kết quả đã có), `refused` (quá 12), `error` khi `ok` `false` |
| `validator` | mỗi lần bộ luật 4.5 chạy trên một bản lịch (bản nháp của model, bản server tự xếp) | `validate` | không còn vi phạm                                                     | `violations`: mã luật theo thứ tự                                          |
| `repair`    | mỗi vòng sửa của 4.2 (bản lịch bị gửi lại cho model)                    | `repair round <n>` | luôn `true`                                                          | `rules`: mã luật của bản bị gửi lại                                        |

Tool trả `{"error": ...}` vì thiếu dữ liệu (không có dự báo, không đọc được hồ sơ) vẫn là `ok` `true`: chỉ tham
số sai mới là cấu trúc sai. Bước là chuỗi mở: client bỏ qua `kind` lạ.

**Giới hạn đã dừng lượt** (`limitHit`, chuỗi mở, `null` khi không có): `tool-calls` (một lần gọi tool bị từ chối: quá
12 của kế hoạch, hay quá phần 7 của các lượt 4.1), `deadline` (hết 90 giây của kế hoạch), `repairs` (hết 2 vòng sửa
mà lịch còn vi phạm), `plan-spent` (kế hoạch đã hết phần của lượt 4.1 khi lượt bắt đầu), `server-schedule` (lịch do
server tự xếp). Lượt chạm nhiều giới hạn ghi giới hạn **đầu tiên**. Lượt bị cắt ở 120 giây của route là `outcome`
`timeout`, không phải `limitHit`.

**Kế hoạch** (`planSeq`): kế hoạch thứ mấy của cuộc theo ranh giới của 4.4, từ 0, cùng cách tính với giới hạn của
lượt.

**Log của lượt** (`logs`): các dòng log ghi trong span `agent_turn` của lượt, theo thứ tự, tối đa 200 dòng, mỗi
`message` và mỗi giá trị trong `fields` tối đa 2 KiB (cắt bớt). Dòng ghi **sau** khi lượt đã lưu (cảnh báo lưu
trace thất bại, alert của 4.11) không nằm trong `logs` của lượt; chúng ở stdout và ở `api_logs` (dưới đây).

**Định dạng log của api**: mỗi dòng stdout là một JSON object
`{ "time", "level", "service": "atp-api", "target", "message", "fields", "run_id"?, "conversation_id"?, "turn"? }`
(ba trường cuối khi dòng nằm trong span `agent_turn`). `LOG_FORMAT=text` giữ định dạng chữ cũ (để chạy local).

**Dòng log được lưu** (`api_logs`): mọi dòng mức `INFO` trở lên, trong lượt hay ngoài lượt (mở, kiểm, lưu phiên lập
lịch, báo cáo địa điểm, alert, lúc khởi động, cảnh báo), cũng được lưu 14 ngày với các UUID dòng đó nhắc tới, cùng
giới hạn 2 KiB như `logs` của lượt. Admin tìm mọi dòng của một `run_id`, cuộc chat, phiên hay id khác qua
`docs/contract/admin.md` 5.18. Lưu không bao giờ chặn hay làm lỗi lượt hay request.

### 4.11 SLO và alert

**SLO**: 90% lượt (4.1 và 4.2) kết thúc trong 60 giây, tính trên các lượt có `startedAt` trong 60 phút gần nhất,
chỉ xét khi cửa sổ có ít nhất 5 lượt. Các số là cấu hình của api: `SLO_TURN_SECONDS` (60), `SLO_TARGET_PERCENT`
(90), `SLO_WINDOW_MINUTES` (60), `SLO_MIN_TURNS` (5). Giá trị sai thì api ghi cảnh báo và dùng mặc định.

**Alert** `turn-latency`: sau mỗi lượt đã ghi vào `agent_runs`, api tính SLO. Vi phạm mà chưa có alert đang mở thì
ghi một dòng `agent_alerts` (lúc bắn, phần trăm đạt, ngưỡng, số lượt, `runId` của lượt vừa xong) và một dòng log
`WARN` `slo alert fired` có `alert_id`; tối đa một alert đang mở mỗi `rule`, kể cả khi hai lượt xong cùng lúc. SLO
đạt lại thì alert đang mở được đóng (`resolvedAt`). Khi `ALERT_WEBHOOK_URL` được đặt, alert vừa bắn được gửi
`POST` JSON `{ "content": "..." }` (dạng webhook của Discord) chỉ gồm tên luật, các con số, `runId` và thời điểm,
không bao giờ có tên, email hay chữ người dùng gõ; `notified` là webhook trả 2xx. Tính SLO, ghi alert và gửi webhook
không bao giờ làm lượt hay tin của nó lỗi; lỗi chỉ được log.

**Chi phí model**: token × giá mỗi 1M token theo micro-USD (số nguyên): `LLM_PRICE_INPUT_MICROUSD_PER_M` (300000 =
US$0.30), `LLM_PRICE_OUTPUT_MICROUSD_PER_M` (2500000 = US$2.50), so với `LLM_SPEND_CAP_MICROUSD` mỗi tháng (5000000 =
US$5). Chỉ để hiển thị (admin.md 5.15): cap cứng vẫn là project không gắn billing (README).

### 4.12 Trace gửi tới Phoenix (tuỳ chọn, mặc định tắt)

Khi `HERMES_PHOENIX_ENDPOINT` (URL OTLP/HTTP, kết thúc bằng `/v1/traces`) được đặt trong env của api, mỗi lượt 4.1
hay 4.2 chạy nền, kể cả lượt lỗi hay `timeout`, được gửi tới server Arize Phoenix đó thành **một trace**. Để trống
thì không gửi gì. Các lời gọi model khác (Agent CLI, gợi ý bạn đồng hành) không được gửi.

- Trace id là `runId` của 4.10 bỏ dấu gạch; session là id cuộc chat. Span gốc là lượt; mỗi bước của `steps` (4.10)
  là một span con. Tham số và kết quả của một lần gọi tool nằm ở span của tool đó, không lặp lại trong span của model.
- `HERMES_PHOENIX_API_KEY` gửi dạng `Authorization: Bearer`, không bao giờ được log. `HERMES_PHOENIX_PROJECT` là tên
  project, mặc định `claw-tracing`.
- `HERMES_PHOENIX_CAPTURE` quyết định chữ nào rời server:
  - `metadata`: chỉ id của lượt và cuộc, tên bước, thời gian, token, tên model, `outcome`, giới hạn, mã luật và
    `detail` của bước;
  - `sanitized` (mặc định, cũng là khi giá trị lạ): thêm yêu cầu của người dùng, câu trả lời họ nhận, `messages` gửi
    tới model (4.9) và câu trả lời của model, sau khi thay email, số điện thoại Việt Nam và chuỗi giống key. Tên
    người do người dùng tự gõ **không** được nhận ra;
  - `full`: như trên, nguyên văn.
- Không bao giờ gửi id người dùng hay `logs` của lượt.
- Gửi ở task nền sau khi tin của lượt đã lưu, tối đa 5 giây, không gửi lại. Lỗi chỉ được log cảnh báo: lượt, tin và
  `agent_runs` không bị ảnh hưởng.

## 5. Thay đổi

- Trong version 1 chỉ có thay đổi **thêm**: trường mới trong response, trường tuỳ chọn mới trong request,
  problem type mới, **mã luật mới** (vd `rain-outdoor` khi có thời tiết), tool mới. Client bỏ qua trường lạ
  và hiện `message` của mã luật lạ.
- Thay đổi khác (đổi tên, bỏ trường, đổi kiểu hay đơn vị, siết luật request, đổi status) là **breaking**
  và đi qua đường dẫn mới `/v2/agent/...`. Ngoại lệ: trước lần phát hành đầu tiên (chưa có client
  nào ngoài web của repo này), thay đổi breaking được làm tại chỗ và ghi vào bảng dưới.
- Mọi thay đổi sửa file này trước, trong commit riêng, rồi mới tới code và test.

| Ngày        | Thay đổi                                                  |
| ----------- | --------------------------------------------------------- |
| 03 Dec 2026 | Version 1: `POST /agent/suggest`, `POST /agent/schedule`. |
| 04 Dec 2026 | Thêm: tài nguyên Question; `questions` trong dạng `question` của 4.1 (không breaking). |
| 04 Dec 2026 | Mô tả bước lập kế hoạch và lần nhắc lại ở lượt cuối (4.4); response không đổi. |
| 04 Dec 2026 | Thêm: `context` (tokens, limit) trong cả hai dạng của 4.1 (không breaking).     |
| 05 Dec 2026 | Thêm: lịch sử chat. `conversationId`, `answers` trong request 4.1; `conversationId` trong response 4.1 và request 4.2; bước 6b; 4.6, 4.7; `conversation-not-found` (không breaking). |
| 07 Dec 2026 | **Breaking, trước khi phát hành** (chưa có client): `POST /agent/suggest` lưu tin rồi trả `202` `{ conversationId, messageId, contextLimit }`, Agent chạy nền, câu trả lời là một tin của 4.7 (4.1) nhận qua Supabase Realtime (4.8). Thêm `id`, `contextTokens`, `kind` `error` trong 4.7. Không có `/v2`. |
| 07 Dec 2026 | **Breaking, trước khi phát hành**: `POST /agent/schedule` cũng lưu tin rồi trả `202` như 4.1, lịch là một tin `schedule` (hoặc `error`) nhận qua 4.8. `conversationId` của 4.2 thành bắt buộc; thêm `pinnedIds`, `droppedIds`; thêm `kind` `selection` (4.7); bước 8 của mục 2. Không có `/v2`. |
| 10 Dec 2026 | Theo brief của môn: 7 tool (thêm `get_profile`, `get_weather`, mục 4.4); luật `rain-outdoor` và `over-group-budget` (4.5); `groupBudgetVnd`, `memberCapsVnd` trong TripRequest, `cost.groupBudgetVnd` (không breaking: trường và mã luật mới). Giới hạn giữ 12 lần gọi tool, 2 vòng sửa, 90 giây. |
| 13 Dec 2026 | Thêm `limitReached` trong ScheduleReply: chạm giới hạn thì web hiện cảnh báo đỏ, kể cả khi lịch qua hết luật. |
| 13 Dec 2026 | `/agent/schedule` bước 6c: `placeIds` phải là ứng viên của tin `candidates` mới nhất trong cuộc, không bỏ qua được xác nhận 1 bằng request gửi thẳng. |
| 13 Dec 2026 | Điểm ghim bắt buộc có trong lịch: luật `pinned-missing` cho `/agent/schedule`. |
| 13 Dec 2026 | Thêm `ruleWarnings` trong ScheduleReply và tài nguyên RuleWarning: ngày không có dự báo thì mỗi điểm ngoài trời có cảnh báo `rain-unchecked` thay vì luật mưa lặng lẽ không chạy (4.5). Không breaking: cảnh báo không đổi `complete`. Tên `warnings` đã dùng cho câu chữ về giới hạn của lượt nên cảnh báo của bộ luật có trường riêng. |
| 13 Dec 2026 | Tin `candidates` có ít nhất 8 điểm khi dữ liệu đủ: server thêm điểm đủ điều kiện (`addedByServer`, mới trong Candidate), thiếu thì `warnings` nói vì sao (không breaking: trường mới). |
| 13 Dec 2026 | Lượt tìm server tự chạy ở bước lập kế hoạch **tính** vào 12 lần gọi tool của lượt (trước đây không tính, nên một lượt 4.1 có thể chạy quá 12 lần gọi tool). Mọi lần gọi tool trong lượt đều tính, dù ai khởi động; số lần gọi tool lượt ghi lại gồm cả chúng (4.4). Response không đổi. |
| 13 Dec 2026 | Lượt có nhóm: `tripId` tuỳ chọn trong request 4.1 và 4.2, `tripId` trong `payload` của tin `candidates`; bước 6d; lỗi `trip-not-found`. Có nhóm thì `people`, `groupBudgetVnd`, `memberCapsVnd` là của nhóm, không lấy từ body hay model (không breaking: trường và problem type mới). |
| 13 Dec 2026 | Lượt có nhóm: request chỉ siết được mức tiền của nhóm, không nới. `people` luôn là số thành viên; `groupBudgetVnd` là số nhỏ hơn trong của request và `budgetVnd` của nhóm; `memberCapsVnd` của request (chỉ là số tiền, không id) chỉ được dùng khi số nhỏ nhất của nó thấp hơn mọi cap của nhóm, khi đó là cap của mọi thành viên. Một ngày của chuyến nhiều ngày gửi được phần của ngày đó. |
| 14 Dec 2026 | Thêm 4.9: những gì rời server tới model (không tên, email hay id người dùng) và nhật ký prompt tuỳ chọn `AGENT_PROMPT_LOG` (mặc định tắt). Response không đổi. |
| 14 Dec 2026 | Dữ liệu chỉ tới model qua 7 tool: tin mở đầu của 4.2 chỉ còn `request`, mã, tên và ghim (trước đây có giờ mở, món, giá, phút đi đường và giờ mưa). Server chạy `get_menu`, `get_travel_time` và `get_weather` như lần gọi tool thật, tính vào 12, nên model của 4.2 còn 9 lần gọi tool. Thêm `placeIds` cho `get_menu` và `get_travel_time` (một lần gọi cho mọi điểm). Response không đổi. |
| 14 Dec 2026 | Mọi tham số của 7 tool được kiểm (bảng tham số ở 4.4): tham số lạ, sai kiểu hay ngoài khoảng trả `{"error": ...}` cho model thay vì bị bỏ qua hay kẹp lại (trước đây `interest` lạ, `maxPriceLevel` ngoài 1–4, `limit` ngoài 1–30, `district`/`limit`/`category` sai kiểu bị bỏ qua, `compute_cost` cắt sau 24 stop). Response của api không đổi. |
| 14 Dec 2026 | Giới hạn tính cho cả kế hoạch: 12 lần gọi tool và 90 giây chung cho lượt 4.1 ra `candidates` và lượt 4.2 sau nó (trước đây mỗi lượt có riêng 12 lần và 90 giây, nên một kế hoạch dùng được 24 lần và 180 giây). Thêm `limitReached`, `toolCalls`, `seconds` trong `payload` của tin `candidates` (tin cũ đọc là `false`, `0`, `0`); 4.2 chạy với phần còn lại. Hết 90 giây ở 4.1 khi đã biết `request` thì trả `candidates` do code chọn với `limitReached` thay vì `agent-failed`. Web hiện cảnh báo đỏ trên danh sách điểm khi `limitReached`. |
| 14 Dec 2026 | Tham số được kiểm trước khi bước lập kế hoạch điền `day` hay trả kết quả đã có (4.4): trước đây khi bước này bật, `day` sai kiểu bị thay bằng ngày đi và `limit` ngoài 1–30 của một lượt tìm đã có kết quả được trả kết quả thay vì lỗi. Response của api không đổi. |
| 14 Dec 2026 | Định nghĩa một kế hoạch (4.4): từ yêu cầu tới một lịch; kế hoạch mới chỉ bắt đầu ở lượt 4.1 đầu tiên sau một tin `schedule`. Thêm `toolCalls`, `seconds` trong `payload` của tin `question` (4.1) và trong ScheduleReply (mục 3), tin cũ đọc là `0`, `0`. Lượt 4.1 trừ phần mọi tin `question`, `candidates` của kế hoạch đã dùng; lượt 4.2 trừ thêm phần các tin `schedule` trước đó từ cùng tin `candidates`. Trước đây một lượt hỏi lại không ghi gì nên lượt 4.1 sau nó có lại trọn 12 lần và 90 giây, và mỗi lượt 4.2 từ cùng tin `candidates` lại có trọn phần tin đó để lại. |
| 14 Dec 2026 | Phần của lượt 4.1 (4.4): các lượt 4.1 của kế hoạch dùng tối đa 7 lần gọi tool và 50 giây, giữ lại 5 lần và 40 giây cho lượt 4.2 (trước đây lượt 4.1 dùng được cả 12 lần và 90 giây, nên tin `candidates` hết giờ để lại lượt 4.2 không còn giây nào và lượt đó luôn `agent-failed`). Lượt 4.2 quá ít phần còn lại để gọi model, hoặc chạm giới hạn mà chưa có bản lịch, trả lịch server tự xếp với `limitReached` thay vì `agent-failed`. Câu cảnh báo hết giờ của 4.1 nói 50 giây. |
| 14 Dec 2026 | Mở lượt 4.2 (4.4): một điểm thì server không chạy `get_travel_time` (trước đây chạy, nhận lỗi và mất một lần gọi tool); prompt hệ thống nêu đúng các tool đã chạy và số lần gọi tool còn lại (trước đây luôn nói ba lần đã chạy). Response không đổi. |
| 14 Dec 2026 | 4.9 nói rõ chữ nào không phải kết quả tool tới model (prompt, chữ người dùng gõ, yêu cầu chuyến đi với số người, tổng và cap chỉ là con số, câu nhắc và danh sách vi phạm của vòng sửa) và rằng dữ liệu điểm chỉ tới qua kết quả tool, ngoài lời vi phạm của vòng sửa. Không đổi hành vi. |
| 14 Dec 2026 | Ranh giới kế hoạch (4.4): một kế hoạch mới cũng bắt đầu ở lượt 4.1 sau một tin `candidates` (đề xuất mới thay đề xuất cũ) và sau tin `question` kết thúc kế hoạch; lượt 4.2 thuộc kế hoạch của tin `candidates` mới nhất. Lượt 4.1 bắt đầu khi phần của lượt 4.1 đã hết thì không gọi model mà trả tin `question` cố định với `limitReached` `true` (mới, tuỳ chọn trong `payload` của `question`). Trước đây phần của lượt 4.1 cộng mọi tin `question` và `candidates` từ tin `schedule` cuối, nên vài lượt hỏi lại hay một lần "gợi ý khác" làm mọi tin sau đó của cuộc thành `agent-failed` mãi mãi. |
| 14 Dec 2026 | `limitReached` (mục 3, 4.1, 4.4) chỉ `true` khi một giới hạn thật sự chạm: một lần gọi tool bị từ chối (vượt phần còn lại trong lượt, trả ở lượt không có tool, hay lần server tự chạy khi mở 4.2 không còn phần), hết thời gian, hết vòng sửa, hoặc lịch do server tự xếp. Dùng đúng tới lần gọi tool cuối rồi trả lời là `false`. Ở lượt không có tool model vẫn được sửa lịch theo vòng sửa. Trước đây `limitReached` bật ngay khi số lần gọi bằng mức trần, nên một lượt 4.1 bình thường dùng đủ 7 lần và lượt 4.2 bình thường dùng đủ 5 lần đều bị cảnh báo đỏ. |
| 14 Dec 2026 | Phần thời gian (4.4): lượt 4.1 của kế hoạch có 65 giây, lượt 4.2 giữ 25 giây (trước đây 50 và 40); lần gọi lập kế hoạch dùng tối đa 3/5 thời gian còn lại của lượt (trước đây 1/3, tức khoảng 17 giây, ít hơn một lần gọi model đo được nên bước lập kế hoạch hay bị bỏ). Hết 65 giây ở 4.1 khi chưa biết `request` mà đã tìm được điểm thì trả tin `question` với `limitReached` kết thúc kế hoạch, thay vì `agent-failed`. Câu cảnh báo hết giờ của 4.1 nói 65 giây. Chia 7 và 5 lần gọi tool không đổi. |
| 14 Dec 2026 | Thêm `toolCalls`, `seconds` trong `payload` của tin `error` (tin cũ đọc là `0`, `0`); chúng tính vào kế hoạch (4.4) như các tin khác. Trước đây tin `error` không ghi gì, nên một lượt tốn lần gọi tool rồi lỗi được thử lại với trọn phần cũ. Thêm bước 6a và lỗi `409 turn-in-progress` (problem type mới): gửi vào một cuộc khi lượt trước của nó chưa xong bị chặn, vì phần kế hoạch được đọc trước `202` nên hai request song song từng cùng nhận trọn phần còn lại. Trước đây gửi tiếp khi lượt trước chưa xong không bị chặn. |
| 15 Dec 2026 | `pinned-missing` cũng chạy khi lưu lịch có `conversationId` (`docs/contract/itineraries.md` mục 3.2 "Điểm đã ghim"). |
| 15 Dec 2026 | `travel-too-long` (4.5) cũng khi `travel_times` không có số phút giữa hai điểm liền nhau (trước đây không có vi phạm nào, nên lịch qua luật dù không biết đường đi); trừ điểm đã `overlap`. Siết luật, làm tại chỗ trước khi phát hành (chỉ web của repo này là client), như các thay đổi breaking ở trên. Ghi rõ điểm vắt qua giờ nghỉ trưa là `outside-opening-hours` (không đổi hành vi). `items` của một điểm vẫn có thể rỗng: không có luật nào cho điểm không chọn món (`docs/contract/itineraries.md` mục 3.2). |
| 15 Dec 2026 | Điểm dừng không có món: lúc lưu là vi phạm `no-item` (`docs/contract/itineraries.md` 3.2 "Món ở mỗi điểm"); trong lịch Agent, server thêm một món rẻ nhất của điểm đó, số lượng 1, trước khi chạy bộ luật (4.5 "Món ở mỗi điểm"). Thay cho câu "`items` của một điểm vẫn có thể rỗng" ở dòng trên. |
| 15 Dec 2026 | Mỗi request tới gateway có đúng một tin `system` (4.9): câu báo nhóm nằm trong tin đó, sau prompt, không còn là tin `system` thứ hai mà Gemini bỏ đi. Không đổi gì với client. |
| 15 Dec 2026 | Agent CLI (4.9): `search_places` lọc theo sở thích của thành viên và mức chi mỗi người, tối đa 30 điểm; prompt xếp hạng liệt kê tối đa 30 điểm (trước đây gần như cả 150). Api không đổi. |
| 15 Dec 2026 | Mở lượt 4.2 (4.4): sau các lượt tool server tự chạy là một tin `user` cố định. Trước đây lượt hiện tại kết thúc bằng các lần gọi tool do server tạo, Gemini (OpenAI-compat) trả `400` và mọi lượt 4.2 thành `agent-unavailable` (đo bằng `web_agent_live`, `runs/web/`). Response không đổi. |
| 16 Dec 2026 | 4.9: vòng tool của 4.1 có câu báo số bài đăng gần đây của du khách theo `placeId`, không tính bài `promo`, không kèm chữ của bài. Response không đổi. |
| 22 Dec 2026 | Nhật ký mỗi lượt (brief: "tools called, repair rounds, violations blocked"): thêm `repairRounds`, `violationsBlocked` trong ScheduleReply (mục 3) và trong `payload` của tin `error` (4.7); tin cũ đọc là `0`, `[]`; lượt quá 120 giây ghi `0`, `[]` (4.1). Trước đây số vòng sửa chỉ ghi vào log của server và vi phạm đã chặn không được ghi ở đâu. Không breaking: trường mới. |
| 23 Dec 2026 | Thêm 4.10: mỗi lượt có `runId`, mọi dòng log của lượt mang `run_id`, trace từng bước (model, tool, validator, vòng sửa) lưu ở `agent_runs` cho admin (`admin.md` 5.13, 5.14). Response không đổi. |
| 23 Dec 2026 | 4.10: `limitHit`, `planSeq`, `logs` của lượt, log stdout dạng JSON. Thêm 4.11 (SLO, alert, chi phí model). Response 4.1–4.9 không đổi. |
| 23 Dec 2026 | Thêm mã cảnh báo `public-holiday` (4.5 "Ngày lễ"): ngày đi là ngày lễ thì `ruleWarnings` có một cảnh báo không chặn; prompt của 4.1, 4.2 dặn Agent nói về ngày lễ. Không breaking: mã cảnh báo mới, client đã phải chấp nhận mã lạ. |
| 24 Dec 2026 | 4.10: mọi dòng log `INFO` trở lên của api được lưu 14 ngày ở `api_logs`, tìm theo id qua `admin.md` 5.18. Response không đổi. |
| 29 Dec 2026 | Thêm 4.12: gửi trace mỗi lượt 4.1, 4.2 tới Phoenix khi `HERMES_PHOENIX_ENDPOINT` được đặt (mặc định tắt); `HERMES_PHOENIX_CAPTURE` chọn chữ nào rời server. Response không đổi. |
| 30 Dec 2026 | Ngày đi hợp lý. Prompt của bước lập kế hoạch, 4.1 và 4.2 nêu các bước làm theo thứ tự (4.4 "Quy trình trong prompt"): đặt bữa ăn trước, xếp tuyến ít quay lại, lấp kín khung giờ, tiêu gần mức chi. Thêm `advice` trong ScheduleReply và trong kết quả `validate_plan` (4.5 "Ngày đi hợp lý": `meal-missing`, `idle-gap`, `long-stay`, `route-detour`, `budget-underused`), không chặn và không đổi `complete`; tin cũ đọc là `[]`. Thêm `shortestOrder` trong kết quả `get_travel_time` của nhiều điểm. 4.1: số điểm tối thiểu theo độ dài khung giờ (8 tới 12, trước đây luôn 8), server thêm điểm ăn cho từng bữa trước và không quá 3 điểm cùng loại; `reason` của điểm server thêm và câu cảnh báo danh sách ngắn đổi chữ cho khớp. Trước đây một lịch 08:00–21:00 có thể chỉ có bữa sáng, hết lúc 18:00 và tiêu 55% mức chi mà vẫn qua mọi luật. Không breaking: trường mới. |
| 30 Dec 2026 | Ăn uống dồn. Thêm mã gợi ý `eating-in-a-row` (4.5 "Ngày đi hợp lý"): hai điểm ăn cách nhau chưa tới 120 phút, hoặc hai quán cà phê liền nhau. `get_menu` ở 4.2 trả thêm `category` của từng điểm. Prompt của 4.2 (4.4 "Quy trình trong prompt"): mỗi bữa chỉ một điểm ăn, xen kẽ điểm ăn uống với điểm tham quan, và thứ tự ưu tiên khi các mục tiêu vướng nhau (không thêm quán để kín giờ hay cho đủ tiền). Câu của `budget-underused` đổi chữ: không còn gợi ý thêm món, thêm bữa. `meal-missing` nêu điểm ăn (`restaurant`, `street_food`) trước các điểm loại khác có món ăn. Trước đây một lịch có hai nhà hàng liền nhau buổi trưa và bốn quán cà phê liền nhau buổi chiều vẫn không có gợi ý nào. Không breaking: mã mới trong tập mở, trường mới. |
