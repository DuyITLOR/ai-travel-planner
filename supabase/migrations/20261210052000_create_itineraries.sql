-- Lịch trình đã lưu: lịch đi chơi một ngày mà người dùng bấm lưu, do Agent dựng hoặc tự xếp tay.
-- Contract: docs/contract/itineraries.md. api Rust đọc/ghi dưới vai trò `authenticated` của người
-- gọi (db::begin_as), nên RLS và quyền cột dưới đây là lớp chặn cuối.
--
-- Chỉ lưu những gì người dùng chọn: id địa điểm, giờ, id món, số lượng, ghi chú. Tên, giá, thời
-- gian đi lại, chi phí và vi phạm do api tính lại từ places/menu_items/travel_times mỗi lần đọc,
-- nên không có số tiền nào nằm ở đây ngoài trần chi người dùng tự đặt.
--
-- Dùng chung cho mọi nguồn (`source`): thêm nguồn mới chỉ cần nới check của cột đó. Chia sẻ cho
-- nhóm về sau là một bảng thành viên trỏ tới itineraries.id, không phải đổi hai bảng này.

-- ---------- itineraries ----------
create table public.itineraries (
  id                    uuid primary key default gen_random_uuid(),
  user_id               uuid not null references public.profiles (id) on delete cascade,
  title                 text not null check (char_length(btrim(title)) between 1 and 80),
  -- TripRequest của docs/contract/agent.md mục 3. Giờ là 'HH:MM' theo Asia/Ho_Chi_Minh, đúng
  -- dạng api nhận và trả; chuỗi 'HH:MM' so sánh được theo thứ tự thời gian.
  day                   date not null,
  start_time            text not null check (start_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
  end_time              text not null check (end_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
  people                smallint not null check (people between 1 and 20),
  -- Số nguyên đồng, trong khoảng JavaScript đọc được chính xác (2^53 - 1).
  budget_per_person_vnd bigint not null check (budget_per_person_vnd between 0 and 9007199254740991),
  interests             text[] not null default '{}',
  -- Điểm xuất phát người dùng gõ; chỉ để hiển thị.
  origin                text check (char_length(origin) between 1 and 120),
  -- Lịch đến từ đâu: Agent dựng, hay người dùng tự xếp.
  source                text not null default 'manual' check (source in ('agent', 'manual')),
  -- Cuộc chat của Agent đã dựng lịch; xoá cuộc chat thì lịch vẫn còn.
  conversation_id       uuid references public.agent_conversations (id) on delete set null,
  created_at            timestamptz not null default now(),
  updated_at            timestamptz not null default now(),
  constraint itineraries_window check (end_time > start_time),
  constraint itineraries_interests_size check (cardinality(interests) <= 10)
);

-- Danh sách "lịch của tôi", sửa gần nhất trước.
create index itineraries_user_id_updated_at_idx
  on public.itineraries (user_id, updated_at desc);
create index itineraries_conversation_id_idx
  on public.itineraries (conversation_id) where conversation_id is not null;

-- ---------- itinerary_stops ----------
create table public.itinerary_stops (
  itinerary_id uuid not null references public.itineraries (id) on delete cascade,
  -- Thứ tự trong ngày, từ 0; api ghi theo giờ bắt đầu.
  position     smallint not null check (position between 0 and 11),
  -- Không cascade: một địa điểm đang nằm trong lịch của ai đó thì không xoá được khỏi places.
  place_id     text not null references public.places (id),
  start_time   text not null check (start_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
  end_time     text not null check (end_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
  -- [{"itemId": "...", "quantity": 1}]: món đã chọn cho một người. Giá đọc từ menu_items.
  items        jsonb not null default '[]'
    check (jsonb_typeof(items) = 'array' and jsonb_array_length(items) <= 20),
  note         text check (char_length(note) between 1 and 200),
  primary key (itinerary_id, position),
  constraint itinerary_stops_window check (end_time > start_time)
);

create index itinerary_stops_place_id_idx on public.itinerary_stops (place_id);

-- ---------- RLS: mỗi người chỉ thấy và sửa lịch của mình ----------
alter table public.itineraries enable row level security;
alter table public.itinerary_stops enable row level security;

create policy "users read their own itineraries" on public.itineraries
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users create their own itineraries" on public.itineraries
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
create policy "users update their own itineraries" on public.itineraries
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);
create policy "users delete their own itineraries" on public.itineraries
  for delete to authenticated
  using ((select auth.uid()) = user_id);

-- Điểm dừng đi theo lịch chứa nó.
create policy "users read the stops of their itineraries" on public.itinerary_stops
  for select to authenticated
  using (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.user_id = (select auth.uid())
  ));
create policy "users add stops to their itineraries" on public.itinerary_stops
  for insert to authenticated
  with check (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.user_id = (select auth.uid())
  ));
create policy "users remove stops from their itineraries" on public.itinerary_stops
  for delete to authenticated
  using (exists (
    select 1 from public.itineraries i
    where i.id = itinerary_id and i.user_id = (select auth.uid())
  ));

-- Supabase mặc định cấp mọi quyền trên bảng public cho anon/authenticated: thu hồi hết rồi cấp
-- lại đúng những gì người dùng được làm. id, user_id sau khi tạo, created_at và updated_at không
-- sửa được; điểm dừng không có UPDATE (api thay cả danh sách: xoá rồi chèn lại).
revoke all on public.itineraries from anon, authenticated;
revoke all on public.itinerary_stops from anon, authenticated;

grant select, delete on public.itineraries to authenticated;
grant insert (user_id, title, day, start_time, end_time, people, budget_per_person_vnd,
              interests, origin, source, conversation_id)
  on public.itineraries to authenticated;
grant update (title, day, start_time, end_time, people, budget_per_person_vnd,
              interests, origin, source, conversation_id)
  on public.itineraries to authenticated;

grant select, delete on public.itinerary_stops to authenticated;
grant insert (itinerary_id, position, place_id, start_time, end_time, items, note)
  on public.itinerary_stops to authenticated;

-- updated_at do database đặt (hàm có sẵn từ *_create_travel_profiles.sql).
create trigger itineraries_touch_updated_at
  before update on public.itineraries
  for each row execute function private.touch_updated_at();
