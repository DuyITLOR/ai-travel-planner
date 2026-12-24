# AI Travel Planner

Lập lịch trình du lịch TP.HCM bằng AI, kèm chia sẻ và đánh giá địa điểm.
Proposal: [`docs/proposal/`](docs/proposal/) (bản đầy đủ: `proposal-full.docx`).

## Thành viên

| MSSV     | Họ tên            | Phụ trách chính                                                 |
| -------- | ----------------- | --------------------------------------------------------------- |
| 23127178 | Lê Nhựt Duy       | Dữ liệu & menu, sổ địa điểm, bạn đồng hành, đo chất lượng Agent |
| 23127334 | Nguyễn Thành Dâng | Giao diện, lịch trình & chi tiêu, bài đăng                      |
| 23127344 | Trương Thành Đạt  | Hạ tầng, nhóm, Agent & tool                                     |

## Cấu trúc

```
apps/
  web/              Next.js 15 (App Router) — deploy: container trên VPS (mục Deploy)
    src/app/        route và layout
    src/components/ component dùng lại
    src/lib/        supabase client, api client
  api/              Rust (Axum + Tokio) — deploy: container trên VPS (mục Deploy)
    src/main.rs     khởi động server, logging, graceful shutdown
    src/lib.rs      build_app: router, CORS, trace, AppState
    src/config.rs   đọc biến môi trường
    src/db.rs       pool Postgres của Supabase (`sqlx`) + ping
    src/routes/     mỗi tính năng một module; health.rs = GET /health
    tests/          integration test (gọi router trực tiếp, không mở port)
    package.json    chỉ để `pnpm` ở root gọi được cargo
packages/
  shared/           schema Zod cho web; khớp tay với struct Rust của api
docs/               proposal, spec, báo cáo
supabase/           config.toml (Supabase CLI) và migrations/ (schema SQL)
deploy/             compose, Dockerfile, script deploy lên VPS (CD: .github/workflows/cd.yml)
render.yaml         blueprint deploy api lên Render (cách cũ)
```

## Bắt đầu

Yêu cầu: Node 20 (`.nvmrc`), pnpm 10 (`corepack enable`), `rustup`: lần đầu chạy `cargo`, rustup tự cài Rust 1.100.0
theo `apps/api/rust-toolchain.toml` (cùng bản với CI).

```bash
pnpm install --frozen-lockfile
(cd apps/api && rustup toolchain install)                 # toolchain 1.100.0 theo rust-toolchain.toml
cargo fetch --locked --manifest-path apps/api/Cargo.toml  # tải sẵn crate Rust
cp apps/api/.env.example apps/api/.env
cp apps/web/.env.example apps/web/.env.local
pnpm dev            # web :3000, api :4000 (cargo run)
```

Kiểm tra api: `curl localhost:4000/health` → `db` là `connected`, `not_configured` hoặc `error`.

Thêm tính năng cho api: tạo `src/routes/<ten>.rs`, khai báo trong `src/routes/mod.rs` và gắn route vào `router()`.
Truy vấn trong handler qua `State<AppState>` → `state.db.pool()` rồi dùng `sqlx::query(...)`.
Khi đổi JSON trả về, sửa schema tương ứng trong `packages/shared` trong cùng PR.

### Database: Supabase (Postgres)

Api nối thẳng vào Postgres bằng `sqlx`; web dùng `@supabase/supabase-js` cho đăng nhập (Supabase Auth) và realtime.

- **Project trên cloud:** tạo project ở supabase.com, bấm **Connect**, lấy chuỗi **Session pooler** (cổng 5432)
  điền vào `DATABASE_URL` trong `apps/api/.env`. Lấy Project URL và anon key điền vào `apps/web/.env.local`.
  Không dùng Transaction pooler (cổng 6543) cho api.
- **Chạy local (cần Docker):** `supabase start`, rồi đặt
  `DATABASE_URL=postgresql://postgres:postgres@127.0.0.1:54322/postgres`. URL và key cho web xem bằng `supabase status`.
- **Đổi schema:** `supabase migration new <ten>` tạo file SQL trong `supabase/migrations/`;
  áp dụng local bằng `supabase db reset`, lên cloud bằng `supabase db push` (sau khi `supabase link`).
  Bảng nào web đọc trực tiếp thì phải bật Row Level Security.

### Dữ liệu địa điểm

Bộ dữ liệu dùng chung trong `data/` (xem `data/README.md`) nằm trong 3 bảng: `places` (150 điểm),
`menu_items` (món/vé, giá VND nguyên) và `travel_times` (mọi cặp `from_place_id` → `to_place_id`,
phút đi xe máy và mét). Schema ở `supabase/migrations/*_create_places.sql`; RLS cho phép mọi người đọc, không ai ghi qua API.

**Phiên bản dữ liệu:** bộ 150 điểm kiểm tra ngày **24/11/2026** (`data/README.md`), đưa vào repo ở commit
`5c59c1d` (27/11/2026). Từ đó tới 09/12/2026 chỉ trường `images` của `places.json` thay đổi; eval không đọc
trường này. Bản eval đang commit (`runs/dev/`, lần chạy ngày 15/12/2026) chạy trên dữ liệu hiện tại, cộng
`eval/dev-set/weather.json`.

Nạp hoặc cập nhật sau khi sửa file JSON (cần `DATABASE_URL` trong `apps/api/.env`; chạy lại được):

```bash
cd apps/api && cargo run --bin seed_places
```

### Bài đăng (`/community`)

Web gọi api Rust (`/posts`, `/comments`, `/me`; contract: [`docs/contract/posts.md`](docs/contract/posts.md)),
kèm access token của phiên Supabase. api chạy mỗi truy vấn trong một transaction đã chuyển sang vai trò
`authenticated` (hoặc `anon` cho khách) với `sub` của token, nên RLS và quyền cột trong
`supabase/migrations/*_create_posts.sql` và `*_restrict_post_insert_columns.sql` vẫn là lớp chặn cuối
(client không tự đặt được `id`, `created_at`).

- Bảng `profiles` (tên hiển thị, lấy từ ô "Tên hiển thị" lúc đăng ký hoặc tên Google), `posts`, `post_likes`, `post_comments`.
- Ảnh không đi qua api: bucket public `post-images` (≤ 5 MB, JPG/PNG/WebP). Trình duyệt tải thẳng lên
  `<user id>/<uuid>.<ext>`, api chỉ nhận đường dẫn; khi xoá bài, api trả lại đường dẫn để web xoá ảnh khỏi Storage.
- Bài "Quảng bá" chỉ cho tài khoản có `profiles.is_verified_business = true`. Tạm bật bằng SQL đến khi có trang duyệt (F9):
  `update public.profiles set is_verified_business = true where id = '<user id>';`
- Cần chạy cả web lẫn api (`pnpm dev`); api tắt thì trang vẫn mở nhưng báo không tải được bảng tin.

Test quyền (pgTAP, cần Docker): `supabase db start` rồi `supabase test db`. File test: `supabase/tests/database/`.
Test contract của api: `apps/api/tests/posts_contract.rs` (chạy trong `pnpm test`, không cần database).

### Hồ sơ du lịch (`/profile/travel`)

Người đã đăng nhập chọn sở thích, nhịp đi, mức chi một ngày và thời gian thường rảnh (mục "Hồ sơ" trên thanh
điều hướng). Web gọi api Rust (`GET` và `PUT /me/travel-profile`; contract:
[`docs/contract/travel-profile.md`](docs/contract/travel-profile.md)), cũng dưới vai trò `authenticated` của người gọi.

- Bảng `travel_profiles` (`supabase/migrations/*_create_travel_profiles.sql`): hồ sơ là riêng tư, mỗi người
  chỉ đọc và ghi dòng của mình; `updated_at` do database đặt.
- Sở thích dùng đúng 17 tag của `places.interests` (`data/README.md`) để Agent so được với địa điểm. Danh sách
  tag có ba bản phải khớp nhau: check trong migration, `INTERESTS` trong `apps/api/src/travel_profile/model.rs`
  và trong `packages/shared/src/travelProfile.ts` (test của api và của shared so chúng với migration và contract).
- Test: `apps/api/tests/travel_profile_contract.rs` và `supabase/tests/database/travel_profiles_rls.test.sql`.

### Đăng nhập (Supabase Auth)

Web đăng nhập bằng email/mật khẩu hoặc Google; phiên lưu trong cookie (`@supabase/ssr`).

- Trang: `/sign-in`, `/sign-up`. Supabase gọi lại `/auth/callback` (Google, link xác nhận email); đăng xuất là `POST /auth/sign-out`.
- `src/middleware.ts` làm mới phiên mỗi request và chặn route cần đăng nhập
  (danh sách `PROTECTED_PREFIXES` trong `src/lib/auth/routes.ts`; thêm tiền tố khi làm trang mới).
- api kiểm tra token bằng khoá công khai của project (`SUPABASE_URL` trong `apps/api/.env`, api tự tải
  `/auth/v1/.well-known/jwks.json`); `SUPABASE_JWT_SECRET` chỉ cần cho project còn ký token HS256.
- Trong Server Component/Action: `currentUser()` hoặc `supabaseServer()` ở `src/lib/supabase/server.ts`;
  trong Client Component: `supabaseBrowser()` ở `src/lib/supabase/client.ts`.
- **Cloud:** Authentication → URL Configuration: Site URL = domain web, Redirect URLs thêm
  `http://localhost:3000/auth/callback` và `https://<domain>/auth/callback`.
  Bật Google ở Authentication → Providers (OAuth client từ Google Cloud Console, redirect URI
  `https://<project-ref>.supabase.co/auth/v1/callback`). Đặt mật khẩu tối thiểu 8 ký tự cho khớp form.
- **Local:** `cp supabase/.env.example supabase/.env`, điền client id/secret Google rồi `supabase start`.

## Lệnh

Mỗi lệnh kiểm tra chạy cả phần TypeScript lẫn Rust.

| Lệnh                           | Việc                                                                    |
| ------------------------------ | ----------------------------------------------------------------------- |
| `pnpm dev`                     | Chạy web và api                                                         |
| `pnpm lint`                    | ESLint toàn repo + `cargo clippy --all-targets --locked -- -D warnings` |
| `pnpm format` / `format:check` | Prettier + `cargo fmt` / `cargo fmt --check`                            |
| `pnpm typecheck`               | `tsc --noEmit` từng package + `cargo check --all-targets --locked`      |
| `pnpm test`                    | Vitest từng package + `cargo test --locked`                             |
| `pnpm build`                   | Build tất cả (`next build`, `cargo build --release --locked`)           |

CI (`.github/workflows/ci.yml`) chạy **đúng các lệnh trên** (bốn lệnh kiểm tra + build), mỗi lệnh một job: `lint` → `pnpm lint`,
`format` → `pnpm format:check`, `typecheck` → `pnpm typecheck`, `test` → `pnpm test`, cộng job `build` → `pnpm build` (web và api).
Ruleset "Protect main" có 5 required check: bốn job đầu và job `eval` (agent CLI chạy model thật trên dev set rồi chấm bằng
`eval/eval.mjs`, xem _Agent CLI_). Một check đỏ thì PR không merge được.

Clone mới, cài Node 20 + pnpm 10 + rustup, chạy `pnpm install --frozen-lockfile` (như CI) rồi bốn lệnh kiểm tra là xanh; không cần `.env`.
`pnpm install` không tải toolchain Rust hay crate nào. Để chạy bốn lệnh kiểm tra khi đã ngắt mạng, cài đủ trước khi ngắt:

```bash
pnpm install --frozen-lockfile
(cd apps/api && rustup toolchain install)  # hoặc: rustup toolchain install 1.100.0 --profile minimal -c clippy,rustfmt
cargo fetch --locked --manifest-path apps/api/Cargo.toml
# ngắt mạng, rồi:
pnpm lint && pnpm format:check && pnpm typecheck && pnpm test
```

## Agent CLI

Một lệnh, chạy từ thư mục gốc: nhận một thư mục dữ liệu và một file request, ghi `plans.jsonl`,
`tool-log.jsonl` và `usage.jsonl` (token mỗi request) vào thư mục `--out`.

Build một lần khi còn mạng (không tính vào thời gian chạy), rồi chạy binary đã build:

```bash
cargo build --manifest-path apps/api/Cargo.toml --release --locked --bin agent_eval
./apps/api/target/release/agent_eval --data data --requests eval/dev-set/requests.jsonl --out runs/dev
```

- Model lấy từ `LLM_GATEWAY_BASE_URL`, `LLM_GATEWAY_MODEL`, `LLM_GATEWAY_API_KEY` trong env của process
  (vd nạp `marking.env` bằng `set -a; . ./marking.env; set +a`); CLI còn đọc thêm `apps/api/.env` nếu có, nhưng
  `dotenvy` không ghi đè biến đã đặt, nên giá trị trong env (của `marking.env`) luôn thắng.
- The only model host for the held-out run is `generativelanguage.googleapis.com` (Gemini's OpenAI-compatible endpoint `https://generativelanguage.googleapis.com/v1beta/openai`); see [`PA4.md`](PA4.md#model-host-the-held-out-run-must-reach).
- Không có mạng hay key: thêm `--no-model`, địa điểm được xếp theo sở thích, không gọi model.
- Chấm lại bằng eval của lớp: `node eval/eval.mjs --data data --requests eval/dev-set/requests.jsonl --plans runs/dev/plans.jsonl --tools runs/dev/tool-log.jsonl`.
  `eval-report.txt` của bản đang commit được chấm trong container `node:22-alpine` với repo gắn ở `/repo`, nên
  đầu báo cáo ghi `/repo/...` thay vì đường dẫn máy (lệnh trong [`runs/dev/README.md`](runs/dev/README.md)).
  Thư mục `data/` phải có `weather.json` của dev set (đã có sẵn trong repo).

## Contract và contract test

- Lưu lịch và chia sẻ cho nhóm: `POST /itineraries` có `tripId` ([`docs/contract/itineraries.md`](docs/contract/itineraries.md) mục 3.2),
  luật tiền `over-budget` và `over-group-budget`. Test: `apps/api/tests/itineraries_contract.rs`, `itineraries_in_trips_contract.rs`.
- `POST /plans/{planId}/save` của PA#2 đã **ngừng từ PA#3**: sau bước kiểm token luôn trả `410 endpoint-retired`
  ([`docs/contract/save-plan.md`](docs/contract/save-plan.md) mục 0; phần còn lại của file là lịch sử). `GET /plans/{planId}` giữ nguyên.
  Test: `apps/api/tests/save_plan_contract.rs` và `packages/shared/test/plan.test.ts`. Tất cả chạy trong `pnpm test`.
- Bảng lỗi trong contract được test đọc trực tiếp: sửa code mà không sửa contract (hoặc ngược lại) thì CI đỏ.

## Model và spending cap

- api gọi model qua một gateway kiểu OpenAI (`LLM_GATEWAY_BASE_URL`, `LLM_GATEWAY_API_KEY`, `LLM_GATEWAY_MODEL`
  trong `apps/api/.env`). Model của bản eval PA#3 đang commit (`runs/dev/`, 15/12/2026): **`gemini-3.5-flash-lite`** qua endpoint
  OpenAI-compatible của Google (`https://generativelanguage.googleapis.com/v1beta/openai`), free tier; tối 14/12
  `gemini-3.5-flash` trả `503` (quá tải) ở mọi lần thử. Bản deploy đọc model từ `LLM_GATEWAY_MODEL` trong env của server, đặt là
  `gemini-3.5-flash-lite` (cùng model với bản eval); token và chi phí của PA#3–PA#4 đo trên Agent CLI và trên Agent của web chạy **local**; chi phí một lịch trên **bản deploy** đo ở PA#5 (10 lịch của phần so sánh ngày 24/12/2026, trung vị US$0,0080; xem `PA5.md` và `docs/manual-vs-agent.md`). Gateway tự host (đã chạy thử `qwen3.6-27b`) dùng
  được với cùng code.
- Với Google phải để `LLM_GATEWAY_SEND_TIMEOUT` tắt: Google trả `400` cho trường `timeout` trong body.
- `AGENT_PROMPT_LOG` (tuỳ chọn, mặc định tắt): đường dẫn một file; khi đặt, api và Agent CLI nối mỗi request gửi tới
  model thành một dòng JSON (`at`, `turn`, `conversationId`, `toolChoice`, tên `tools`, mảng `messages`), không bao
  giờ có API key hay header. Dùng để tự kiểm tra prompt không chứa tên, email hay id người dùng: xem mục 4.9 của
  [`docs/contract/agent.md`](docs/contract/agent.md). Không đặt thì không ghi gì. Ví dụ đã commit:
  [`runs/dev/prompt-log.jsonl`](runs/dev/prompt-log.jsonl) (12 dòng, một dòng cho mỗi request của bản eval).
- Spending cap: key thuộc một Google Cloud project **không gắn billing account** (free tier). Không có billing thì
  Google không tính tiền được: vượt quota free thì request bị từ chối (429), không phát sinh chi phí. Đây là cap
  cứng duy nhất; budget của Google Cloud chỉ gửi cảnh báo, không chặn. Nếu sau này phải bật billing: đặt budget
  US$5/tháng có cảnh báo ở 50/90/100% và hạ quota requests/ngày của Generative Language API trong Cloud Console.
- Giới hạn của Agent (`apps/api/src/agent/run.rs`, mục 4.4 của [`docs/contract/agent.md`](docs/contract/agent.md)):
  một kế hoạch trên web dùng tối đa **12 lần gọi tool** và **90 giây**, tính chung cho mọi lượt của nó: các lượt
  đề xuất điểm (`/agent/suggest`, kể cả các lượt hỏi lại, và cả lượt lỗi) dùng chung tối đa **7 lần và 65 giây**,
  luôn giữ **5 lần và 25 giây** cho lượt xếp lịch (`/agent/schedule`; 3 lần server tự chạy, `compute_cost`,
  `validate_plan`). Lần gọi tool server tự chạy cũng tính. Tự sửa lịch tối đa 2 vòng. Một kế hoạch mới (trọn 12
  lần, 90 giây) bắt đầu ở tin nhắn đầu tiên sau một lịch, sau một danh sách điểm (đề xuất mới thay đề xuất cũ) hay
  sau câu trả lời cố định báo kế hoạch đã hết phần đề xuất, nên cuộc chat không bao giờ kẹt. Mỗi cuộc chỉ chạy
  một lượt một lúc (gửi tiếp khi lượt trước chưa xong là `409 turn-in-progress`). Chỉ khi thật sự chạm giới hạn
  (một lần gọi tool bị từ chối, hết giờ, hết vòng sửa, hay lịch do server tự xếp) web mới hiện cảnh báo đỏ
  (`limitReached`) trên danh sách điểm hoặc trên lịch; dùng vừa đủ số lần rồi trả lời thì không.
- Token đo được của bản eval đang commit (CLI, 15/12/2026, [`runs/dev/usage.jsonl`](runs/dev/usage.jsonl)):
  12/12 lịch trình do model xếp hạng, trung bình **1.257 token vào + 130 token ra cho một lịch trình** của
  `gemini-3.5-flash-lite` (prompt chỉ liệt kê tối đa 30 điểm `search_places` trả về). Giá của Google: US$0.30
  cho 1M token vào và US$2.50 cho 1M token ra, nên một lịch trình tốn (1.257 × 0.30 + 130 × 2.50) / 10⁶ =
  (377,1 + 325) / 10⁶ ≈ **US$0.0007**; cả 12 request của dev set (15.088 token vào + 1.554 token ra) khoảng
  US$0.0084. Bản chạy 14/12, khi prompt còn liệt kê gần cả 150 điểm: 5.222 + 155 token, khoảng US$0.0020.
- Agent của web (các route `/agent/suggest`, `/agent/schedule`) đo với model thật, chạy **local** chứ không trên bản
  deploy: [`web_agent_live`](apps/api/src/bin/web_agent_live.rs) dựng đúng router của api với các store trong bộ nhớ
  (như contract test) và 150 điểm của `data/`, rồi chạy một kế hoạch qua HTTP: lượt đề xuất, xác nhận 1 (giữ 6 điểm,
  ghim 1, bỏ 4), lượt xếp lịch. Lần chạy 15/12/2026 trên `gemini-3.5-flash-lite` ([`runs/web/`](runs/web/README.md)):
  5 lần gọi model, 8/12 lần gọi tool, 7,4/90 giây, `limitReached` `false`, lịch qua luật, có điểm ghim, không có điểm
  đã bỏ; **16.477 token vào + 1.181 token ra**, tức (16.477 × 0.30 + 1.181 × 2.50) / 10⁶ = (4.943,1 + 2.952,5) / 10⁶
  ≈ **US$0.0079 cho một lịch trình trên web**. `pnpm test` không chạy lệnh này (test không gọi model):

  ```bash
  rm -f runs/web/prompt-log.jsonl
  LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/prompt-log.jsonl \
    cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- --data data --out runs/web
  ```

  Lịch của **nhóm** (thêm `--group`, ra [`runs/web/group/`](runs/web/README.md#group-plan-group)): nhóm 3 thành viên
  trong store bộ nhớ, mỗi người một cap (350.000, 300.000, 400.000đ) và sở thích riêng trong hồ sơ, tổng 850.000đ,
  dự báo đóng băng của `data/weather.json` đọc như ngày 15/12 nên ngày đi 19/12 nằm trong 7 ngày của luật mưa.
  Lần chạy 15/12/2026: 4 lần gọi model, 7/12 lần gọi tool, 6,9/90 giây, `limitReached` `false`, lịch qua luật với mức
  của nhóm (231.000đ mỗi người, tổng 693.000đ), luật mưa có chạy (không giờ nào trên 60%), điểm nào cũng có món;
  **12.244 token vào + 921 token ra**, tức (12.244 × 0.30 + 921 × 2.50) / 10⁶ = (3.673,2 + 2.302,5) / 10⁶ ≈
  **US$0.0060**. Lệnh: như trên, với `AGENT_PROMPT_LOG=runs/web/group/prompt-log.jsonl` và `--out runs/web/group --group`.

- Lần đo ngày 13/12/2026 với `gemini-3.5-flash` (3/12 request có trả lời, prompt còn liệt kê gần cả 150
  điểm): trung bình 5.078 token vào + 239 token ra. Giá US$1.50 cho 1M token vào và US$9 cho 1M token ra (mức các trang theo dõi giá bên thứ ba liệt kê
  ngày 09/12/2026; trang giá của Google không còn liệt kê model này), nên một lịch trình tốn
  (5.078 × 1.50 + 239 × 9) / 10⁶ = (7.617 + 2.151) / 10⁶ ≈ US$0.0098. Chi tiết: mục "Data, tokens and price"
  của [`PA3.md`](PA3.md), số liệu trong [`runs/dev/`](runs/dev/) và [`runs/tokens/`](runs/tokens/).
- Key chỉ nằm ở môi trường của api (`apps/api/.env` khi chạy local, `deploy/.env` trên VPS). Không bao giờ trong `apps/web` hay `NEXT_PUBLIC_*`.
- Test không bao giờ gọi model thật.

## Làm việc với AI assistant

- Luật cho assistant: [`CLAUDE.md`](CLAUDE.md) (stack, lệnh, quy ước, điều cấm, quyền 3 mức).
- Quyền được máy thực thi: [`.claude/settings.json`](.claude/settings.json) (`allow` / `ask` / `deny`).
- Nhật ký dùng AI: [`AI-LOG.md`](AI-LOG.md).

## Quy trình

- Mỗi việc là một issue trên GitHub Projects; nhánh đặt tên `feat/<issue>-mo-ta`, `fix/...`, `chore/...`.
- Mở PR vào `main`; ruleset "Protect main" chỉ cho merge khi 5 check `lint`, `format`, `typecheck`, `test`, `eval` xanh. Chưa bắt buộc approval: nhóm 3 người, merge bằng merge commit.
- Không commit `.env` hay key dịch vụ; key chỉ nằm ở backend.

## Deploy

- **Bản đang chạy (PA#3):** https://ai-travel-planner.duyitlor.dev, trên một VPS dùng chung. `deploy/docker-compose.yml`
  dựng hai container `travel-web` và `travel-api` (`deploy/docker/*.Dockerfile`), Caddy có sẵn của VPS trỏ vào chúng
  (`deploy/Caddyfile.travel`). Database là Supabase cloud. CD (`.github/workflows/cd.yml`) chạy
  `deploy/scripts/deploy.sh` trên runner self-hosted của VPS sau khi CI xanh trên `main`, hoặc bấm tay ở tab
  Actions. Biến môi trường nằm trong `deploy/.env` trên VPS (không có trong git); web chỉ nhận `NEXT_PUBLIC_*`.
- **Cách cũ, vẫn dùng được:** web trên Vercel (Root Directory = `apps/web`, đặt `NEXT_PUBLIC_*`); api trên Render →
  New → Blueprint (đọc `render.yaml`, runtime Rust), điền `WEB_ORIGIN`, `DATABASE_URL`, `SUPABASE_URL` (bắt buộc để
  nhận token đăng nhập) và `SUPABASE_JWT_SECRET` (nếu còn dùng HS256).
