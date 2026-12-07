-- Bật Supabase Realtime cho agent_messages: web subscribe INSERT của cuộc đang mở để nhận tin Agent
-- ngay khi api ghi xong, không phải chờ response HTTP (IDEA-agent-realtime.md).
--
-- Ai nhận event: Realtime kiểm tra policy select sẵn có
-- ("users read messages of their own conversations"), nên chỉ chủ cuộc nhận được tin.
--
-- Cloud đã bật bằng tay trong SQL Editor ngày 07/12/2026; khối dưới bỏ qua nếu bảng đã có trong
-- publication, để chạy lại trên cloud không lỗi.
do $$
begin
  if not exists (
    select 1
      from pg_publication_tables
     where pubname = 'supabase_realtime'
       and schemaname = 'public'
       and tablename = 'agent_messages'
  ) then
    alter publication supabase_realtime add table public.agent_messages;
  end if;
end
$$;
