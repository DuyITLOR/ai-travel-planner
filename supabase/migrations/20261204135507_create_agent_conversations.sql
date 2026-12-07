-- Lịch sử chat với Agent lập lịch (/trips/new): mỗi người có nhiều cuộc trò chuyện, mỗi cuộc là
-- một chuỗi tin theo thứ tự.
--
-- Ai ghi: chỉ api (apps/api, kết nối bằng DATABASE_URL với role postgres, là chủ bảng nên không bị
-- RLS chặn). Tin của Agent phải là tin model thật sự trả, nên web không được tự chèn hay sửa tin;
-- client chỉ được đọc cuộc của mình, đổi tên và xoá cuộc của mình.

-- ---------- agent_conversations ----------
create table public.agent_conversations (
  id         uuid primary key default gen_random_uuid(),
  user_id    uuid not null references auth.users (id) on delete cascade,
  -- Tên hiện ở danh sách lịch sử; api đặt từ tin đầu tiên, người dùng đổi được.
  title      text not null check (char_length(btrim(title)) between 1 and 80),
  created_at timestamptz not null default now(),
  -- Thời điểm tin mới nhất, để xếp danh sách "gần đây nhất trước". Trigger bên dưới cập nhật.
  updated_at timestamptz not null default now()
);

create index agent_conversations_user_id_updated_at_idx
  on public.agent_conversations (user_id, updated_at desc);

-- ---------- agent_messages ----------
create table public.agent_messages (
  -- identity thay vì created_at để giữ đúng thứ tự khi hai tin cùng một thời điểm.
  id              bigint generated always as identity primary key,
  conversation_id uuid not null references public.agent_conversations (id) on delete cascade,
  role            text not null check (role in ('user', 'assistant')),
  -- Dạng tin, khớp những gì web hiện (docs/contract/agent.md 4.1, 4.3):
  --   text        tin thường của người dùng
  --   answers     người dùng trả lời form câu hỏi; payload = [{question, answer}]
  --   question    Agent hỏi lại; payload = {questions: [...]}
  --   candidates  Agent đề xuất địa điểm; payload = {request, candidates, warnings}
  --   schedule    lịch đã dựng từ /agent/schedule; payload = lịch như response
  kind            text not null check (kind in ('text', 'answers', 'question', 'candidates', 'schedule')),
  -- Chữ gửi cho model ở lượt sau (với answers là đúng chuỗi của contract 4.3). Tin người dùng tối
  -- đa 2000 ký tự (AGENT_MESSAGE_MAX); tin Agent có thể dài hơn nên chặn rộng hơn.
  text            text not null check (char_length(text) between 1 and 8000),
  payload         jsonb check (payload is null or jsonb_typeof(payload) in ('object', 'array')),
  -- Số token lượt này đã dùng (contract 4.1 `context.tokens`); null khi gateway không báo.
  context_tokens  integer check (context_tokens >= 0),
  created_at      timestamptz not null default now(),
  check ((role = 'user') = (kind in ('text', 'answers'))),
  check ((kind = 'text') = (payload is null))
);

create index agent_messages_conversation_id_id_idx
  on public.agent_messages (conversation_id, id);

-- ---------- updated_at theo tin mới nhất ----------
create or replace function private.touch_agent_conversation()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  update public.agent_conversations
     set updated_at = new.created_at
   where id = new.conversation_id;
  return new;
end;
$$;

create trigger agent_messages_touch_conversation
  after insert on public.agent_messages
  for each row execute function private.touch_agent_conversation();

-- ---------- quyền ----------
alter table public.agent_conversations enable row level security;
alter table public.agent_messages enable row level security;

-- Lịch sử chat là riêng tư: không có policy nào cho anon.
create policy "users read their own conversations" on public.agent_conversations
  for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "users rename their own conversations" on public.agent_conversations
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);
create policy "users delete their own conversations" on public.agent_conversations
  for delete to authenticated
  using ((select auth.uid()) = user_id);

create policy "users read messages of their own conversations" on public.agent_messages
  for select to authenticated
  using (exists (
    select 1 from public.agent_conversations c
     where c.id = conversation_id
       and c.user_id = (select auth.uid())
  ));

-- Supabase cấp sẵn mọi quyền trên bảng public cho anon/authenticated. Thu hồi hết rồi cấp lại đúng
-- phần client được làm: đọc, đổi tên (chỉ cột title), xoá cuộc. Không ai ngoài api được chèn tin.
revoke all on public.agent_conversations, public.agent_messages from anon, authenticated;
grant select, delete on public.agent_conversations to authenticated;
grant update (title) on public.agent_conversations to authenticated;
grant select on public.agent_messages to authenticated;
