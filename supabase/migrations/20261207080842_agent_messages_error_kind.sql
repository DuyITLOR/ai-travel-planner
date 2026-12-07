-- Thêm dạng tin `error` cho agent_messages (docs/contract/agent.md 4.7, 4.8):
--   error  lượt chạy nền của POST /v2/agent/suggest không ra câu trả lời (Agent lỗi, gateway không
--          dùng được, database lỗi lúc chạy, hoặc quá 120 giây). role = assistant;
--          payload = {type, status} của problem (mục 2); text là một câu tiếng Việt cho người dùng.
--
-- Chỉ nới rộng ràng buộc: mọi dòng cũ vẫn hợp lệ.
alter table public.agent_messages
  drop constraint agent_messages_kind_check,
  add constraint agent_messages_kind_check
    check (kind in ('text', 'answers', 'question', 'candidates', 'schedule', 'error'));
