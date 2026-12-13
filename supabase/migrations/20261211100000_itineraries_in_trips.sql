-- Lưu lịch vào nhóm: docs/contract/itineraries.md mục 3.2 "Lưu vào nhóm" và 4.7.
-- Thành viên của nhóm đọc được lịch đã lưu vào nhóm (cả điểm dừng); sửa và xoá vẫn chỉ người lưu.
-- api chạy dưới quyền `authenticated` của người gọi (db::begin_as): các policy dưới đây là lớp
-- chặn cuối, kể cả khi ai đó gọi thẳng PostgREST bằng anon key.

-- Nhóm bị xoá thì lịch vẫn là của người lưu, chỉ rời nhóm.
alter table public.itineraries
  add column trip_id uuid references public.trips (id) on delete set null;

-- GET /trips/{tripId}/itineraries: lịch của một nhóm, sửa gần nhất trước.
create index itineraries_trip_id_updated_at_idx
  on public.itineraries (trip_id, updated_at desc) where trip_id is not null;

grant insert (trip_id) on public.itineraries to authenticated;
grant update (trip_id) on public.itineraries to authenticated;

-- Chỉ lưu vào nhóm mà mình là thành viên.
drop policy "users create their own itineraries" on public.itineraries;
create policy "users create their own itineraries" on public.itineraries
  for insert to authenticated
  with check (
    (select auth.uid()) = user_id
    and (trip_id is null or private.is_trip_member(trip_id))
  );

drop policy "users update their own itineraries" on public.itineraries;
create policy "users update their own itineraries" on public.itineraries
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check (
    (select auth.uid()) = user_id
    and (trip_id is null or private.is_trip_member(trip_id))
  );

-- Thành viên đọc lịch của nhóm. Policy select cộng dồn (OR) với "users read their own itineraries".
create policy "members read the itineraries of their trips" on public.itineraries
  for select to authenticated
  using (trip_id is not null and private.is_trip_member(trip_id));

create policy "members read the stops of their trips' itineraries" on public.itinerary_stops
  for select to authenticated
  using (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.trip_id is not null and private.is_trip_member(i.trip_id)
  ));
