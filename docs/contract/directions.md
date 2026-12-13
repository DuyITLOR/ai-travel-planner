# Đường đi (`/directions`) — contract, version 1

Hình dạng đường đi theo đường bộ giữa các điểm của một ngày trong lịch trình, để bản đồ lộ trình (trang Lịch
trình, bước xem lại và trang một lịch đã lưu) vẽ bám theo đường phố thay cho đường chim bay. api lấy toạ độ
các điểm trong bảng `places` rồi hỏi [OSRM](https://project-osrm.org/) (dữ liệu © OpenStreetMap contributors,
ODbL); web không gọi thẳng OSRM. Không lưu gì.
Test: `apps/api/tests/directions_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON UTF-8, tên trường `camelCase`. Client bỏ qua trường lạ.
- Đăng nhập: `Authorization: Bearer <access token của Supabase Auth>`. Thiếu, sai hay hết hạn là `401`.
- Request chỉ nhận **id địa điểm**, không nhận toạ độ: api chỉ dẫn đường giữa các địa điểm có trong `places`.
- Toạ độ là cặp `[lon, lat]` (thứ tự GeoJSON), số thực độ thập phân.
- Đường đi là đường **ô tô** của OSRM (máy chủ công khai chỉ có profile ô tô). `distanceM`, `durationS` là của
  đường đó, **không** phải thời gian đi xe máy trong lịch (lịch dùng `travel_times`).
- Một dãy điểm đã hỏi được giữ **7 ngày** (tối đa 1000 dãy, đầy thì bỏ dãy cũ nhất). Lỗi không được giữ: lần
  hỏi sau hỏi lại OSRM.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa URL hay nội dung thô của OSRM). Thành viên thêm: chỉ những gì bảng ghi.

| Slug                     | Status | Title                   | When                                                                                                                     | Extra member                                                 |
| ------------------------ | ------ | ----------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------ |
| `validation`             | 400    | Invalid request         | tham số `places` thiếu hay sai luật ở mục 4.1                                                                            | `errors`: mỗi chỗ sai một `{ "pointer", "detail" }`; `pointer` luôn là `"/places"` |
| `unauthenticated`        | 401    | Authentication required | thiếu token, hoặc token sai/hết hạn/không thuộc project. Kèm header `WWW-Authenticate: Bearer`                           |                                                              |
| `place-not-found`        | 404    | Place not found         | một id đúng dạng nhưng không có địa điểm đó. `detail` nêu id                                                             |                                                              |
| `method-not-allowed`     | 405    | Method not allowed      | method khác `GET`, `HEAD`. Kèm header `Allow: GET, HEAD`                                                                 |                                                              |
| `internal`               | 500    | Internal error          | mọi lỗi khác của server. `detail` là một câu cố định                                                                     |                                                              |
| `database-unavailable`   | 503    | Database unavailable    | api chưa cấu hình database, hoặc không đọc được bảng `places`                                                            |                                                              |
| `directions-unavailable` | 503    | Directions unavailable  | OSRM lỗi, quá 5 giây, trả body quá 1 MiB, JSON sai, `code` khác `"Ok"`, không có đường, hay đường quá 5000 điểm          |                                                              |

Client rẽ nhánh theo `type`. Gặp `type` lạ thì xử theo `status` (4xx: hiện `detail`; 5xx: như `internal`).
Web gặp lỗi `5xx` thì vẽ đường thẳng nối các điểm như trước.

## 3. Tài nguyên: Directions

```json
{
  "places": ["p001", "p004", "p010"],
  "distanceM": 5230,
  "durationS": 840,
  "coordinates": [
    [106.69921, 10.77965],
    [106.69874, 10.77901],
    [106.69523, 10.77711]
  ]
}
```

| Trường        | Luật                                                                                                                       |
| ------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `places`      | đúng dãy id của request, cùng thứ tự                                                                                      |
| `distanceM`   | số nguyên ≥ 0: tổng quãng đường (mét), làm tròn                                                                            |
| `durationS`   | số nguyên ≥ 0: tổng thời gian ô tô (giây) theo OSRM, làm tròn                                                              |
| `coordinates` | 2 đến 5000 cặp `[lon, lat]` theo thứ tự đi, từ điểm đầu tới điểm cuối, đi qua mọi điểm. `lon` trong −180..180, `lat` trong −90..90 |

## 4. Endpoint

### 4.1 `GET /directions?places=<id>,<id>,...` — đường đi theo thứ tự các điểm

`places`: các id địa điểm phân cách bằng dấu phẩy, theo thứ tự đi.

- Từ **2** đến **12** id (12 là số điểm tối đa của một ngày, `docs/contract/itineraries.md`).
- Mỗi id là `p` và đúng 3 chữ số (vd `p001`).
- Hai id **liền nhau** không được trùng (một id được xuất hiện lại sau một điểm khác).
- Dấu phẩy gửi thẳng hay mã hoá `%2C` đều được. Tham số khác bị bỏ qua; `places` có nhiều lần thì lấy lần đầu.

Thứ tự kiểm tra:

0. Method là `GET` hoặc `HEAD`, không thì `405` kèm `Allow: GET, HEAD`.
1. Đăng nhập → `401 unauthenticated`.
2. `places` có và đúng luật ở trên → `400 validation`.
3. Mọi id có trong `places` (bảng) → `404 place-not-found`; không đọc được bảng → `503 database-unavailable`.
4. Dãy này đã có trong cache và chưa quá 7 ngày thì trả nó. Không thì hỏi OSRM; được thì lưu vào cache và trả,
   lỗi thì `503 directions-unavailable`.

`200`: Directions. `HEAD` trả cùng status và header, không có body.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào Directions (vd từng chặng), hay thêm `type` lỗi. Client bỏ qua trường lạ và
xử lý `type` lạ theo `status`.
