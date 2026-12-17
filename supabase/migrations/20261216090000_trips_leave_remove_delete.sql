-- Rời trip, mời ra, chuyển quyền, xoá trip (docs/contract/trips.md 4.8-4.10).
--
-- authenticated vẫn không có quyền delete trên trips / trip_members, cũng không update owner_id:
-- mỗi thao tác là một hàm security definer kiểm tra người gọi (auth.uid()) rồi làm trọn trong
-- một transaction. Hàm khoá dòng trips (for update) như private.join_trip, nên vào trip, rời trip
-- và chuyển quyền của cùng một trip chạy lần lượt.
--
-- Mã lỗi riêng (api đổi thành problem, apps/api/src/trips/pg.rs):
--   ATP05 member-not-found, ATP06 owner-cannot-leave.
-- api kiểm tra thành viên và người tạo trước khi gọi, theo thứ tự của contract; 42501 ở đây chỉ
-- là lớp chặn cuối khi gọi thẳng Supabase.

-- Xoá trip xoá luôn lịch đã lưu vào trip (contract mục 3), không còn chỉ đặt trip_id = null.
-- itinerary_stops đã cascade theo itineraries.
alter table public.itineraries drop constraint itineraries_trip_id_fkey;
alter table public.itineraries
  add constraint itineraries_trip_id_fkey
  foreign key (trip_id) references public.trips (id) on delete cascade;


-- 4.8: p_user_id là người gọi thì rời trip (người tạo không được), là người khác thì người tạo
-- mời ra. Lịch người đó đã lưu vào trip bị xoá cùng lúc.
create function private.remove_trip_member(p_trip_id uuid, p_user_id uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_me     uuid := (select auth.uid());
  v_owner  uuid;
  v_writer text;
begin
  if v_me is null then
    raise exception 'not signed in' using errcode = '42501';
  end if;
  select owner_id into v_owner from public.trips where id = p_trip_id for update;
  if not found or not exists (
    select 1 from public.trip_members where trip_id = p_trip_id and user_id = v_me
  ) then
    raise exception 'not a member of this trip' using errcode = '42501';
  end if;

  if p_user_id = v_me then
    if v_owner = v_me then
      raise exception 'the owner cannot leave' using errcode = 'ATP06';
    end if;
  elsif v_owner <> v_me then
    raise exception 'only the trip owner removes members' using errcode = '42501';
  elsif not exists (
    select 1 from public.trip_members where trip_id = p_trip_id and user_id = p_user_id
  ) then
    raise exception 'member not found' using errcode = 'ATP05';
  end if;

  -- Trigger itineraries_written_by_api (*_itineraries_only_through_api.sql) chặn mọi lệnh ghi lịch
  -- không có dấu của api. Xoá ở đây là hệ quả của việc rời trip mà hàm này đã kiểm tra, không
  -- phải client ghi lịch: đặt dấu ngay quanh lệnh xoá rồi trả lại giá trị cũ.
  v_writer := current_setting('app.itinerary_writer', true);
  perform set_config('app.itinerary_writer', 'api', true);
  delete from public.itineraries where trip_id = p_trip_id and user_id = p_user_id;
  perform set_config('app.itinerary_writer', coalesce(v_writer, ''), true);

  delete from public.trip_members where trip_id = p_trip_id and user_id = p_user_id;
end;
$$;

revoke all on function private.remove_trip_member(uuid, uuid) from public;
grant execute on function private.remove_trip_member(uuid, uuid) to authenticated;


-- 4.9: người tạo trao quyền cho một thành viên. Người tạo cũ vẫn là thành viên, giữ cap.
create function private.transfer_trip(p_trip_id uuid, p_user_id uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_me    uuid := (select auth.uid());
  v_owner uuid;
begin
  select owner_id into v_owner from public.trips where id = p_trip_id for update;
  if v_me is null or not found or v_owner <> v_me then
    raise exception 'only the trip owner hands it over' using errcode = '42501';
  end if;
  if not exists (
    select 1 from public.trip_members where trip_id = p_trip_id and user_id = p_user_id
  ) then
    raise exception 'member not found' using errcode = 'ATP05';
  end if;

  update public.trips set owner_id = p_user_id where id = p_trip_id;
end;
$$;

revoke all on function private.transfer_trip(uuid, uuid) from public;
grant execute on function private.transfer_trip(uuid, uuid) to authenticated;


-- 4.10: người tạo xoá trip; trip_members và itineraries cascade theo.
create function private.delete_trip(p_trip_id uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  delete from public.trips where id = p_trip_id and owner_id = (select auth.uid());
  if not found then
    raise exception 'only the trip owner deletes it' using errcode = '42501';
  end if;
end;
$$;

revoke all on function private.delete_trip(uuid) from public;
grant execute on function private.delete_trip(uuid) to authenticated;
