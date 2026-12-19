-- F8 Nhắn tin 1-1 và mời vào nhóm từ gợi ý bạn đồng hành.
-- Contract: docs/contract/messages.md (và mục 1 của docs/contract/companions.md về chặn).
-- api Rust đọc/ghi dưới vai trò `authenticated` của người gọi (db::begin_as), nên RLS và quyền dưới đây
-- là lớp chặn cuối, kể cả khi ai đó gọi thẳng Supabase bằng anon key:
--   - chỉ đọc được tin mình gửi hoặc nhận, giữa hai người không chặn nhau (chiều nào cũng vậy);
--   - không ai insert/update/delete thẳng: gửi chỉ qua private.send_message / private.send_trip_invite;
--   - tên trip và token trong lời mời do hàm chép từ trips, không nhận từ client.
--
-- Mã lỗi riêng (api đổi thành problem, apps/api/src/messages/pg.rs):
--   ATP04 profile-not-found (như private.join_trip) · ATP20 recipient-not-found · ATP21 trip-not-found ·
--   ATP22 invite-expired · ATP23 trip-full.

create table public.direct_messages (
  id           bigint generated always as identity primary key,
  sender_id    uuid not null references public.profiles (id) on delete cascade,
  recipient_id uuid not null references public.profiles (id) on delete cascade,
  kind         text not null check (kind in ('text', 'trip_invite')),
  body         text check (body is null or (char_length(body) between 1 and 1000 and btrim(body) = body)),
  -- Xoá trip giữ tin mời (tên và token đã chép), chỉ bỏ liên kết: trip_id được null ở mọi loại tin.
  trip_id      uuid references public.trips (id) on delete set null,
  trip_name    text,
  invite_token text,
  created_at   timestamptz not null default now(),
  constraint direct_messages_not_self check (sender_id <> recipient_id),
  constraint direct_messages_kind_shape check (
    (kind = 'text' and body is not null and trip_id is null and trip_name is null and invite_token is null)
    or (kind = 'trip_invite' and body is null and trip_name is not null and invite_token is not null)
  )
);

-- Một cuộc trò chuyện là một cặp không thứ tự; đọc mới nhất trước (contract 4.2).
create index direct_messages_pair_idx on public.direct_messages
  (least(sender_id, recipient_id), greatest(sender_id, recipient_id), id desc);
-- Danh sách cuộc trò chuyện đọc theo từng phía (message_threads), và xoá profile hay trip dò theo khoá
-- ngoài: không có các index này thì mỗi lần là quét cả bảng.
create index direct_messages_sender_idx on public.direct_messages (sender_id, id desc);
create index direct_messages_recipient_idx on public.direct_messages (recipient_id, id desc);
create index direct_messages_trip_idx on public.direct_messages (trip_id) where trip_id is not null;

-- ---------- chặn giữa hai người ----------

-- Có lượt chặn nào giữa a và b, chiều nào cũng vậy. security definer vì user_blocks chỉ cho thấy người mình
-- chặn, không thấy ai chặn mình. Chỉ trả lời cho cặp có người gọi: hỏi về hai người khác luôn là false,
-- nên hàm không cho biết ai chặn ai.
create function private.blocked_between(p_a uuid, p_b uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce((select auth.uid()) in (p_a, p_b), false)
     and exists (
       select 1 from public.user_blocks
       where (blocker_id = p_a and blocked_id = p_b)
          or (blocker_id = p_b and blocked_id = p_a)
     );
$$;

revoke all on function private.blocked_between(uuid, uuid) from public;
grant execute on function private.blocked_between(uuid, uuid) to authenticated;

-- ---------- direct_messages: chỉ đọc ----------

alter table public.direct_messages enable row level security;

create policy "users read their own conversations" on public.direct_messages
  for select to authenticated
  using (
    (select auth.uid()) in (sender_id, recipient_id)
    and not private.blocked_between(sender_id, recipient_id)
  );

revoke all on public.direct_messages from anon, authenticated;
grant select on public.direct_messages to authenticated;

-- ---------- ai nhắn được ai (contract mục 1) ----------

-- Người gọi nhắn được p_other khi: p_other có dòng profiles, khác người gọi, không chặn nhau, và hoặc cả hai
-- đang công khai, hoặc hai người đã có tin với nhau.
create function private.can_message(p_other uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce(
    (select auth.uid()) is not null
    and p_other <> (select auth.uid())
    and exists (select 1 from public.profiles where id = p_other)
    and not private.blocked_between((select auth.uid()), p_other)
    and (
      exists (
        select 1 from public.direct_messages m
        where least(m.sender_id, m.recipient_id) = least((select auth.uid()), p_other)
          and greatest(m.sender_id, m.recipient_id) = greatest((select auth.uid()), p_other)
      )
      or (
        exists (
          select 1 from public.travel_profiles
          where user_id = (select auth.uid()) and is_public
        )
        and exists (
          select 1 from public.travel_profiles
          where user_id = p_other and is_public
        )
      )
    ),
    false
  );
$$;

revoke all on function private.can_message(uuid) from public;
grant execute on function private.can_message(uuid) to authenticated;

-- ---------- gửi ----------

-- Contract 4.3, bước 9–10. Trả id của tin vừa gửi.
create function private.send_message(p_recipient uuid, p_body text)
returns bigint
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_me uuid := (select auth.uid());
  v_id bigint;
begin
  if v_me is null then
    raise exception 'not signed in' using errcode = '42501';
  end if;
  if not exists (select 1 from public.profiles where id = v_me) then
    raise exception 'no profile' using errcode = 'ATP04';
  end if;
  if not private.can_message(p_recipient) then
    raise exception 'recipient not allowed' using errcode = 'ATP20';
  end if;

  insert into public.direct_messages (sender_id, recipient_id, kind, body)
  values (v_me, p_recipient, 'text', p_body)
  returning id into v_id;
  return v_id;
end;
$$;

revoke all on function private.send_message(uuid, text) from public;
grant execute on function private.send_message(uuid, text) to authenticated;

-- Contract 4.4, bước 9–11. Tên trip và token đọc từ trips ở đây, không bao giờ từ client. Khoá dòng trip
-- (for share) để link mời không bị đổi giữa lúc kiểm tra và lúc chép.
create function private.send_trip_invite(p_recipient uuid, p_trip uuid)
returns bigint
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_me   uuid := (select auth.uid());
  v_trip public.trips%rowtype;
  v_id   bigint;
begin
  if v_me is null then
    raise exception 'not signed in' using errcode = '42501';
  end if;
  if not exists (select 1 from public.profiles where id = v_me) then
    raise exception 'no profile' using errcode = 'ATP04';
  end if;
  if not private.can_message(p_recipient) then
    raise exception 'recipient not allowed' using errcode = 'ATP20';
  end if;

  select * into v_trip from public.trips where id = p_trip for share;
  if not found or not exists (
    select 1 from public.trip_members where trip_id = p_trip and user_id = v_me
  ) then
    raise exception 'not a member of this trip' using errcode = 'ATP21';
  end if;
  if v_trip.invite_expires_at <= now() then
    raise exception 'invite expired' using errcode = 'ATP22';
  end if;
  -- Người nhận đã ở trong trip thì trip đủ người cũng không sao (contract 4.4, bước 11).
  if (select count(*) from public.trip_members where trip_id = p_trip) >= 8
     and not exists (
       select 1 from public.trip_members where trip_id = p_trip and user_id = p_recipient
     ) then
    raise exception 'trip full' using errcode = 'ATP23';
  end if;

  insert into public.direct_messages
    (sender_id, recipient_id, kind, trip_id, trip_name, invite_token)
  values (v_me, p_recipient, 'trip_invite', v_trip.id, v_trip.name, v_trip.invite_token)
  returning id into v_id;
  return v_id;
end;
$$;

revoke all on function private.send_trip_invite(uuid, uuid) from public;
grant execute on function private.send_trip_invite(uuid, uuid) to authenticated;

-- ---------- danh sách cuộc trò chuyện (contract 4.1) ----------

-- Mỗi người đã có tin với người gọi một dòng: tin mới nhất và tên, ảnh của người kia. Bỏ cặp có chặn.
create function private.message_threads()
returns table (
  other_id     uuid,
  display_name text,
  avatar_path  text,
  id           bigint,
  sender_id    uuid,
  kind         text,
  body         text,
  trip_id      uuid,
  trip_name    text,
  invite_token text,
  created_at   timestamptz
)
language sql
stable
security definer
set search_path = ''
as $$
  with mine as (
    select m.*,
           case when m.sender_id = (select auth.uid()) then m.recipient_id else m.sender_id end
             as peer
    from public.direct_messages m
    where (select auth.uid()) in (m.sender_id, m.recipient_id)
  ),
  latest as (
    select distinct on (peer) * from mine order by peer, id desc
  )
  select l.peer, p.display_name, p.avatar_path, l.id, l.sender_id, l.kind, l.body, l.trip_id,
         l.trip_name, l.invite_token, l.created_at
  from latest l
  join public.profiles p on p.id = l.peer
  where not private.blocked_between((select auth.uid()), l.peer)
  order by l.id desc
  limit 50;
$$;

revoke all on function private.message_threads() from public;
grant execute on function private.message_threads() to authenticated;

-- ---------- Realtime ----------

-- Web nghe INSERT của cuộc đang mở. Realtime kiểm tra policy select ở trên cho từng người nghe, nên chỉ
-- người gửi và người nhận (không chặn nhau) nhận được tin. Bỏ qua nếu bảng đã có trong publication, để chạy
-- lại không lỗi (như *_agent_messages_realtime.sql).
do $$
begin
  if not exists (
    select 1
      from pg_publication_tables
     where pubname = 'supabase_realtime'
       and schemaname = 'public'
       and tablename = 'direct_messages'
  ) then
    alter publication supabase_realtime add table public.direct_messages;
  end if;
end
$$;
