-- Báo sai thông tin địa điểm (docs/contract/admin.md 4.3, 5.11, 5.12). Chỉ lưu báo cáo; dữ liệu trong
-- places, menu_items và travel_times do admin tự sửa.
create table public.place_reports (
  id              uuid primary key default gen_random_uuid(),
  place_id        text not null references public.places (id) on delete cascade,
  reporter_id     uuid not null references public.profiles (id) on delete cascade,
  reason          text not null check (reason in (
                    'closed', 'wrong_address', 'wrong_description', 'wrong_price', 'wrong_hours',
                    'wrong_route', 'other')),
  detail          text check (detail is null or char_length(detail) between 1 and 500),
  status          text not null default 'open' check (status in ('open', 'resolved', 'dismissed')),
  resolution_note text
    check (resolution_note is null or char_length(resolution_note) between 1 and 500),
  resolved_by     uuid references public.profiles (id) on delete set null,
  resolved_at     timestamptz,
  created_at      timestamptz not null default now(),
  updated_at      timestamptz not null default now(),
  constraint place_reports_other_needs_detail check (reason <> 'other' or detail is not null)
);

-- Gửi lại cùng một lỗi thì cập nhật báo cáo đang chờ, không thêm dòng (4.3).
create unique index place_reports_one_open_idx
  on public.place_reports (reporter_id, place_id, reason)
  where status = 'open';
create index place_reports_status_updated_at_idx
  on public.place_reports (status, updated_at desc);
create index place_reports_place_id_idx on public.place_reports (place_id);

-- Không policy, không quyền: người dùng chỉ báo qua api, và chỉ admin đọc (qua api).
alter table public.place_reports enable row level security;
revoke all on public.place_reports from anon, authenticated;
