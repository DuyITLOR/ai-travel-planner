-- Observer: quyền chỉ đọc các trang quan sát (docs/contract/admin.md 5.13–5.18) và `isObserver` của GET /me
-- (docs/contract/posts.md mục 3).
--
-- Chỉ đặt bằng SQL: update public.profiles set is_observer = true where id = '<uuid>';
-- Bảo vệ như is_admin (*_create_admin.sql): quyền update của profiles là theo cột (display_name, bio,
-- avatar_path) và quyền select cũng theo cột, nên cột mới không ai ghi hay đọc được qua PostgREST. api kiểm cờ
-- bằng vai trò của nó trước khi đọc nhật ký Agent, chỉ số, alert, phiên lập lịch và log.
alter table public.profiles
  add column is_observer boolean not null default false;

-- isObserver của GET /me khi api chạy dưới quyền người gọi, vì cột is_observer không đọc được.
create function private.is_observer()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce(
    (select p.is_observer from public.profiles p where p.id = (select auth.uid())),
    false
  );
$$;

revoke all on function private.is_observer() from public;
grant execute on function private.is_observer() to authenticated;
