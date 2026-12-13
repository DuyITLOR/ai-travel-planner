-- Idempotency-Key của POST /itineraries (docs/contract/itineraries.md mục 4.2): bấm Lưu hai lần hay
-- gửi lại request chỉ tạo một lịch. Key thuộc về người gọi và nằm cùng lịch: xoá lịch thì key
-- được dùng lại. `idempotency_fingerprint` là body JSON của lần lưu đó, để biết lần gửi sau là
-- cùng body (trả lại lịch) hay body khác (422).

alter table public.itineraries
  add column idempotency_key text
    check (idempotency_key is null or char_length(idempotency_key) between 1 and 255),
  add column idempotency_fingerprint jsonb,
  add constraint itineraries_key_has_fingerprint
    check ((idempotency_key is null) = (idempotency_fingerprint is null));

create unique index itineraries_user_idempotency_key_idx
  on public.itineraries (user_id, idempotency_key)
  where idempotency_key is not null;

-- api ghi dưới quyền `authenticated` (và chỉ api ghi được, xem *_itineraries_only_through_api.sql).
grant insert (idempotency_key, idempotency_fingerprint) on public.itineraries to authenticated;
