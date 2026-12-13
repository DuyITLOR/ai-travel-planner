-- Link mời chỉ do database sinh (contract trips.md mục 3, thay đổi 2026-12-11).
-- Bản trước cấp insert/update hai cột invite_token, invite_expires_at cho `authenticated`, nên người
-- tạo gọi thẳng PostgREST đặt được token dễ đoán và hạn năm 9999: luật 7 ngày chỉ còn ở api.
-- Giờ: insert lấy giá trị mặc định của cột, và link mới chỉ qua private.renew_trip_invite.

revoke insert (invite_token, invite_expires_at) on public.trips from authenticated;
revoke update (invite_token, invite_expires_at) on public.trips from authenticated;

-- Contract 4.6: token mới, hạn 7 ngày tính từ bây giờ. Chỉ người tạo; người khác (hay trip không
-- có) nhận 42501, api đã kiểm tra người tạo trước đó nên lỗi này chỉ gặp khi gọi thẳng.
-- security definer vì `authenticated` không còn quyền ghi hai cột này.
create function private.renew_trip_invite(p_trip_id uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  update public.trips
     set invite_token = private.new_invite_token(),
         invite_expires_at = now() + interval '7 days'
   where id = p_trip_id and owner_id = (select auth.uid());
  if not found then
    raise exception 'only the trip owner renews its invite' using errcode = '42501';
  end if;
end;
$$;

revoke all on function private.renew_trip_invite(uuid) from public;
grant execute on function private.renew_trip_invite(uuid) to authenticated;
