# Thời tiết (`/weather`) — contract, version 1

Dự báo theo ngày và ngày lễ ở TP.HCM (F6, proposal mục 3 và CP3). Web hiện dự báo ở trang Khám phá; Agent
(F5) đọc cùng dữ liệu về sau để né điểm ngoài trời khi mưa. api lấy dự báo từ
[Open-Meteo](https://open-meteo.com/) và ngày lễ Việt Nam từ [Nager.Date](https://date.nager.at/); web không
gọi thẳng hai nguồn này. Dữ liệu Open-Meteo theo giấy phép CC BY 4.0: nơi hiện dự báo phải ghi nguồn.
Test: `apps/api/tests/weather_contract.rs` đọc bảng lỗi ở mục 2 của file này.

## 1. Quy ước

- JSON UTF-8, tên trường `camelCase`. Client bỏ qua trường lạ.
- `day` là `YYYY-MM-DD` theo giờ Asia/Ho_Chi_Minh (UTC+07:00).
- Không cần đăng nhập: dữ liệu công khai, không gắn với người dùng nào. Header `Authorization` bị bỏ qua.
- Một vị trí cố định: trung tâm TP.HCM. Mọi điểm của dự án đều trong thành phố.
- Số đo (`precipitationMm`, `tempMaxC`, `tempMinC`) là số thực như nguồn trả về; không phải tiền.
- api lấy dự báo **16 ngày** từ nguồn và giữ bản tốt gần nhất **1 giờ**; response luôn là 14 ngày cắt từ hôm nay
  (giờ Asia/Ho_Chi_Minh), nên một bản lấy trước nửa đêm vẫn đúng sau nửa đêm. Nguồn lỗi thì dùng bản tốt gần
  nhất, dù cũ hơn 1 giờ, **chỉ khi** nó còn đủ 14 ngày tính từ hôm nay.

## 2. Lỗi

Lỗi là RFC 9457 problem details, `Content-Type: application/problem+json`, gồm `type`
(`https://atp.example/problems/<slug>`), `title` (đúng như bảng), `status`, `detail` (một câu về lần lỗi này,
không bao giờ chứa URL hay nội dung thô của nguồn). Không có thành viên thêm.

| Slug                  | Status | Title               | When                                                                                                                          |
| --------------------- | ------ | ------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `method-not-allowed`  | 405    | Method not allowed  | method khác `GET`, `HEAD`. Kèm header `Allow: GET, HEAD`                                                                       |
| `internal`            | 500    | Internal error      | mọi lỗi khác của server. `detail` là một câu cố định                                                                          |
| `weather-unavailable` | 503    | Weather unavailable | Open-Meteo lỗi, quá 5 giây, trả JSON sai hoặc không đủ 14 ngày từ hôm nay, **và** api không có bản tốt nào còn đủ 14 ngày từ hôm nay                            |

Nager.Date lỗi **không** là lỗi: dự báo vẫn trả, với `holidaysAvailable: false` (mục 3).

Client rẽ nhánh theo `type`. Gặp `type` lạ thì xử theo `status` (4xx: hiện `detail`; 5xx: như `internal`).

## 3. Tài nguyên: Weather

```json
{
  "location": {
    "name": "TP. Hồ Chí Minh",
    "lat": 10.7769,
    "lon": 106.7009,
    "timezone": "Asia/Ho_Chi_Minh"
  },
  "holidaysAvailable": true,
  "days": [
    {
      "day": "2026-12-31",
      "weatherCode": 61,
      "summary": "Mưa nhẹ",
      "rainProbabilityMax": 70,
      "precipitationMm": 4.2,
      "tempMaxC": 31.5,
      "tempMinC": 24.1,
      "rainy": true,
      "holiday": null
    },
    {
      "day": "2027-01-01",
      "weatherCode": 2,
      "summary": "Có mây",
      "rainProbabilityMax": 10,
      "precipitationMm": 0,
      "tempMaxC": 32,
      "tempMinC": 23.8,
      "rainy": false,
      "holiday": { "name": "Tết Dương lịch", "nameEn": "New Year's Day" }
    }
  ]
}
```

(Ví dụ chỉ ghi 2 ngày; response thật luôn có đúng 14.)

| Trường                     | Luật                                                                                                                                                  |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `location`                 | cố định như ví dụ                                                                                                                                     |
| `holidaysAvailable`        | `false` khi không lấy được ngày lễ; khi đó mọi `holiday` là `null`                                                                                    |
| `days`                     | **đúng 14** phần tử, ngày liên tiếp, phần tử đầu là hôm nay theo giờ Asia/Ho_Chi_Minh                                                                  |
| `days[].weatherCode`       | mã thời tiết WMO (số nguyên) như Open-Meteo trả. Có thể có mã mới: client không coi là lỗi                                                            |
| `days[].summary`           | mô tả tiếng Việt của `weatherCode`, do server đặt. Mã server không biết thì là `"Không rõ"`                                                            |
| `days[].rainProbabilityMax`| số nguyên 0–100: xác suất mưa cao nhất trong ngày (%). Nguồn không có số thì `0`                                                                        |
| `days[].precipitationMm`   | tổng lượng mưa trong ngày (mm), ≥ 0. Nguồn không có số thì `0`                                                                                         |
| `days[].tempMaxC`, `tempMinC` | nhiệt độ cao nhất, thấp nhất trong ngày (°C), hoặc `null` khi nguồn không có                                                                        |
| `days[].rainy`             | `true` khi `rainProbabilityMax` ≥ **60**. Cùng mốc 60% với luật `rain-outdoor` của `agent.md` mục 4.5 (luật đó xét giờ trên 60%)                                                          |
| `days[].holiday`           | ngày lễ toàn quốc rơi vào ngày đó (`name`: tên tiếng Việt, là `localName` của Nager.Date; `nameEn`: tên tiếng Anh, là `name` của Nager.Date), hoặc `null`. Nhiều ngày lễ trùng một ngày: lấy cái đầu |

## 4. Endpoint

### 4.1 `GET /weather` — dự báo 14 ngày tới

Không có tham số. Thứ tự kiểm tra:

0. Method là `GET` hoặc `HEAD`, không thì `405` kèm `Allow: GET, HEAD`.
1. Có bản tốt chưa quá 1 giờ và còn đủ 14 ngày từ hôm nay thì trả 14 ngày đó. Không thì hỏi nguồn; nguồn trả
   được thì lưu và trả bản mới.
2. Nguồn lỗi mà có bản tốt cũ còn đủ 14 ngày từ hôm nay thì trả 14 ngày đó (`200`). Không có thì
   `503 weather-unavailable`.

Nager.Date lỗi lúc làm mới thì dùng lại ngày lễ của lần lấy được gần nhất (nếu có) và `holidaysAvailable`
vẫn là `true`; chưa từng lấy được thì `false` như mục 3.

`200`: Weather. `HEAD` trả cùng status và header, không có body.

Cùng lần hỏi nguồn, server lấy thêm khả năng mưa **từng giờ** (`hourly.precipitation_probability` của
Open-Meteo) cho Agent: tool `get_weather` và luật `rain-outdoor` của `docs/contract/agent.md` 4.4, 4.5.
Số theo giờ không nằm trong response của endpoint này; nguồn thiếu nó thì `GET /weather` không đổi.

## 5. Thay đổi

Bản sau có thể **thêm** trường vào Weather hay vào mỗi ngày, thêm mô tả cho mã WMO, hay thêm `type` lỗi. Client
bỏ qua trường lạ và xử lý `type` lạ theo `status`.
