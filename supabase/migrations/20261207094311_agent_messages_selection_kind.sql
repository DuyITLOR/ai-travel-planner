-- Thêm dạng tin `selection` cho agent_messages (docs/contract/agent.md 4.2, 4.7):
--   selection  người dùng bấm Xếp lịch (POST /agent/schedule). role = user;
--              payload = {placeIds, pinnedIds, droppedIds}; text theo mẫu cố định của 4.7.
--              Không gửi cho model.
--
-- agent_messages_check là ràng buộc bảng đầu tiên của 20261204135507_create_agent_conversations.sql
-- ((role = 'user') = (kind in ('text', 'answers'))). agent_messages_check1 (payload) giữ nguyên:
-- selection có payload nên đã hợp lệ.
--
-- Chỉ nới rộng ràng buộc: mọi dòng cũ vẫn hợp lệ.
alter table public.agent_messages
  drop constraint agent_messages_kind_check,
  add constraint agent_messages_kind_check
    check (kind in ('text', 'answers', 'selection', 'question', 'candidates', 'schedule', 'error')),
  drop constraint agent_messages_check,
  add constraint agent_messages_check
    check ((role = 'user') = (kind in ('text', 'answers', 'selection')));
