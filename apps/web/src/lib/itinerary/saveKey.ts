// docs/contract/itineraries.md 4.2: một Idempotency-Key cho mỗi body. Bấm Lưu lại (mạng chập
// chờn, bấm hai lần) với đúng body đó dùng lại key cũ, nên api chỉ lưu một lịch; sửa lịch rồi lưu
// thì key mới, vì key cũ đã gắn với body khác (api trả 422 idempotency-key-reused).

export class SaveKeys {
  private last: { body: string; key: string } | null = null;

  /** Key cho `input`: giữ nguyên khi body giống lần gọi trước, tạo mới khi body đổi. */
  for(input: unknown): string {
    const body = JSON.stringify(input);
    if (this.last?.body !== body) this.last = { body, key: crypto.randomUUID() };
    return this.last.key;
  }
}
