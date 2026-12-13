-- Chỉ api ghi được lịch (docs/contract/itineraries.md, phần mở đầu).
--
-- api chạy dưới `authenticated` của người gọi (db::begin_as), nên grants và RLS cho phép người
-- dùng tự ghi lịch của mình. Một client gọi thẳng PostgREST bằng anon key và token của mình cũng
-- có đúng các quyền đó: nó ghi được một lịch chưa qua bộ luật vào nhóm, và các thành viên đọc được.
-- Bộ luật chạy trong api (Rust), không trong database, nên database chỉ chặn được đường ghi:
-- mọi lệnh ghi vào hai bảng phải nằm trong transaction đã đánh dấu
-- `app.itinerary_writer = 'api'` (apps/api/src/itineraries/pg.rs, `as_writer`). Client PostgREST
-- không chạy được SQL và không có hàm nào được public mở ra để đặt biến này.
-- Đọc qua PostgREST vẫn theo RLS như cũ.

create function private.itineraries_written_by_api()
  returns trigger
  language plpgsql
  set search_path = ''
as $$
begin
  -- Độ sâu > 1: lệnh do một khoá ngoại sinh ra (xoá nhóm thì trip_id thành null, xoá người dùng
  -- hay xoá lịch thì xoá theo), không phải lệnh của client.
  if pg_trigger_depth() = 1
     and coalesce(current_setting('app.itinerary_writer', true), '') <> 'api' then
    raise exception 'saved itineraries are written through the api only'
      using errcode = '42501';
  end if;
  return coalesce(new, old);
end;
$$;

create trigger itineraries_written_by_api
  before insert or update or delete on public.itineraries
  for each row execute function private.itineraries_written_by_api();

create trigger itinerary_stops_written_by_api
  before insert or update or delete on public.itinerary_stops
  for each row execute function private.itineraries_written_by_api();
