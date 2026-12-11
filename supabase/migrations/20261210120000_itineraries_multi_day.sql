-- Chuyến nhiều ngày (docs/contract/itineraries.md, thay đổi 10 Dec 2026): một lịch dài 1 tới 7 ngày
-- liền nhau, bắt đầu từ `itineraries.day`. Mỗi điểm dừng nhớ nó thuộc ngày thứ mấy (từ 0).
-- Lịch đã lưu trước đây là lịch một ngày: giá trị mặc định giữ chúng đúng như cũ.

alter table public.itineraries
  add column day_count smallint not null default 1
    constraint itineraries_day_count check (day_count between 1 and 7);

alter table public.itinerary_stops
  add column day_index smallint not null default 0
    constraint itinerary_stops_day_index check (day_index between 0 and 6);

-- Thứ tự là trong từng ngày: mỗi ngày có tới 12 điểm, đánh số lại từ 0.
alter table public.itinerary_stops drop constraint itinerary_stops_pkey;
alter table public.itinerary_stops add primary key (itinerary_id, day_index, position);

-- Quyền cột như *_create_itineraries.sql, thêm hai cột mới.
grant insert (day_count) on public.itineraries to authenticated;
grant update (day_count) on public.itineraries to authenticated;
grant insert (day_index) on public.itinerary_stops to authenticated;
