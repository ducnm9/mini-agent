# mini-agent

[English](README.md) · **Tiếng Việt**

> 📖 **Hướng dẫn sử dụng / User guide:** https://ducnm9.github.io/mini-agent/
> ([Tiếng Việt](docs/vi/src/README.md) · [English](docs/en/src/README.md))
>
> README này là ghi chú kỹ thuật (cách hoạt động bên trong). Build tài liệu trên máy:
> `./docs/build.sh` rồi mở `docs/site/index.html` (cần `cargo install mdbook`); trang web
> tự cập nhật khi push lên `main` (`.github/workflows/docs.yml`).
> Đánh giá hiệu năng và benchmark: [REVIEW.md](REVIEW.md) (tiếng Anh). Đánh giá thực tế với Unsloth: [docs/REVIEW-unsloth.md](docs/REVIEW-unsloth.md) (tiếng Anh).

```bash
cargo install --git https://github.com/ducnm9/mini-agent
```

Một coding agent CLI tối giản (~1 file Rust) gọi **model LLM chạy local**.
Đọc/sửa file và chạy lệnh shell trong thư mục hiện tại, có streaming realtime và
tool-calling loop.

Provider: giao thức **OpenAI** (Ollama, llama.cpp, **LM Studio**, vLLM, Unsloth, hoặc mọi server tương thích
OpenAI bạn đặt tên trong `"providers"`) và endpoint **"responses"** `/api/v1/chat` của LM Studio. Đổi lúc đang
chạy bằng `/provider` (Tab để liệt kê). Xem [Provider](#provider).

## Yêu cầu

- Rust (cargo)
- Một backend LLM đang chạy. Nhanh nhất là Ollama:
  ```bash
  ollama pull qwen2.5-coder:7b
  ollama serve   # mặc định http://localhost:11434
  ```
  > Dùng model **có hỗ trợ tool/function calling** (Qwen 2.5/3 Coder tốt cho việc này).
  > Model nhỏ hay gọi tool sai.

## Build

```bash
cargo build --release
# binary: ./target/release/mini-agent
```

## Cài global (dùng như opencode)

```bash
cargo install --path .
```

Binary vào `~/.cargo/bin/mini-agent` — gọi `mini-agent` ở bất kỳ thư mục nào.
Đảm bảo `~/.cargo/bin` nằm trong `PATH`.

## Gửi ảnh (vision)

Cần **model vision** (vd qwen-VL, hoặc qwen4 trong LM Studio) + provider `openai`.

```bash
# one-shot: cờ --image lặp được
mini-agent --image shot.png "What is in this screenshot?"
mini-agent --image a.png --image b.png "So sánh 2 ảnh này"

# trong REPL: kéo thả ảnh vào terminal rồi gõ câu hỏi (xem "Kéo thả file" bên dưới)
› /Users/me/Desktop/Screenshot\ 2026-12-08\ at\ 10.15.32 AM.png lỗi gì đây?
# hoặc:
› /img ./diagram.png giải thích sơ đồ này
```

Ảnh được đọc → base64 → gửi kèm dưới dạng `image_url` (chuẩn OpenAI vision).
Provider `simple` không hỗ trợ ảnh (sẽ cảnh báo và bỏ qua).

**Ảnh lớn được thu nhỏ trước khi gửi** (cạnh dài 1280px, bằng `sips` có sẵn trên macOS;
máy khác thì gửi nguyên). Đo trên qwen4/LM Studio: ảnh chụp màn hình Retina 2880×1800
tốn ~4k token, tức nửa context 8k; 1440×900 ~1.3k; thu nhỏ còn ~1k.

## Config file

Khỏi gõ flag mỗi lần. Tạo `~/.config/mini-agent/config.json`
(hoặc trỏ đường khác qua env `MINI_AGENT_CONFIG`):

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "yolo": false
}
```

Thứ tự ưu tiên: **flag CLI > biến môi trường > config file > mặc định**.

### Giới hạn bước mỗi lượt (`max_steps`)

Mỗi lần agent hỏi model là một **bước** (model gộp nhiều tool call trong một lần trả lời
thì vẫn tính một bước). Mặc định một lượt tối đa **30 bước** (`"max_steps": 30` trong
config để đổi). Chạm giới hạn thì:

- **Trong REPL**: hỏi `? Đã chạy 30 bước mà chưa xong. Chạy tiếp thêm 30 bước? [Y/n]` —
  Enter chạy tiếp; `n` (hoặc Ctrl-D) dừng và cho model viết báo cáo; **Esc Esc** (hoặc
  Ctrl-C) dừng ngay, không báo cáo.
- **Khi dừng** (hoặc chạy một lần không có terminal để hỏi, hoặc là sub-agent): agent gửi
  thêm một request **không cho gọi tool** (`tool_choice: "none"`) để model **viết báo cáo**:
  đã xong gì, chưa xong gì (lỗi nào còn mở), định làm gì tiếp. Gõ `tiếp tục` là nó làm
  tiếp từ đó. Sub-agent chạm giới hạn trả báo cáo này về cho agent chính.

## Context: giữ model nhanh với context ngắn

Context càng đầy thì mỗi bước càng chậm, nên mini-agent giữ **số token gửi đi thật sự**
luôn nhỏ, thay vì cần cửa sổ lớn:

- **Tự biết ngân sách** — hỏi LM Studio model đang load với context bao nhiêu
  (`/api/v0/models/<model>`), dò lại trước mỗi lượt nên đổi context trong LM Studio là
  agent theo ngay. Backend khác (Ollama…) thì đặt tay: `"context_tokens": 16384` trong
  config, `--context 16384` hoặc env `LLM_CONTEXT`. Không dò được thì mặc định 8192.
- **Dấu nhắc hiện mức dùng** — `[2.1k/8k] ›`. Số này lấy từ ước lượng được **hiệu chỉnh
  theo `prompt_tokens` thật** server trả về mỗi lượt (lệch ~5%).
- **Giới hạn mỗi kết quả tool** ở ~1/6 ngân sách. `read_file` với file lớn trả từng phần kèm
  chân trang `[lines 1-120 of 1700; call read_file with offset=121 to continue]`, và nhận
  `offset`/`limit` để đọc đúng đoạn cần. Output `run_bash` dài được cắt giữa (giữ đầu +
  cuối, vì lỗi thường ở cuối). File chèn qua `@mention` cũng bị giới hạn như vậy.
- **Lược lịch sử theo đợt** — khi vượt 70% ngân sách, các kết quả tool / file đính kèm /
  ảnh **cũ nhất** được thay bằng một dòng tóm tắt cho tới khi còn 50%. Model biết gọi lại
  tool nếu cần. Làm theo đợt chứ không mỗi bước, vì LM Studio tái dùng cache cho phần đầu
  lịch sử không đổi; sửa lịch sử liên tục sẽ buộc nó đọc lại từ đầu, còn chậm hơn.
- **Ghi chú tiến độ khi lược không đủ** — một việc dài tích hàng trăm bước nhỏ; lược xong
  mỗi bước vẫn còn vài dòng, nên context cứ đầy dần (30.9k → 30.8k) và model quên mình đã
  đọc gì, đi đọc lại mãi. Khi sau khi lược vẫn còn trên 60%, agent nhờ model **viết ghi chú
  tiến độ** (không gọi tool): việc gì, đã xong gì (file nào), đã tìm thấy gì kèm
  `file:dòng`, lỗi nào còn mở, bước tiếp theo. Toàn bộ lịch sử cũ được thay bằng
  *yêu cầu của bạn + ghi chú đó*, model làm tiếp từ "bước tiếp theo" và không làm lại việc
  đã xong. Hiện `[context: 31k → 2.4k, lịch sử cũ đã thay bằng ghi chú tiến độ]`.
  Trong một lượt mà phải làm việc này quá 3 lần (context quá nhỏ so với việc) thì model dừng
  và viết báo cáo, gợi ý tăng context hoặc chia nhỏ việc.
- **`/compact`** — làm việc trên ngay lập tức (model ghi chú tiến độ thay lịch sử); nếu không
  được thì lược nội dung cũ. Khác `/clear` là xoá sạch. System prompt cũng nhắc model đọc
  từng phần và giao việc khám phá nhiều file cho `spawn_agent` để chỉ bản tóm tắt quay về.

**Chỉnh LM Studio cho cân bằng** (phần cài đặt khi load model):

| Tùy chọn | Đặt | Vì sao |
|---|---|---|
| Context Length | **16384** | đủ cho task nhiều bước khi đã có các cơ chế trên |
| Flash Attention | **bật** | attention ở context dài nhanh hơn, ít bộ nhớ hơn |
| K/V Cache Quantization | **Q8_0** | KV cache nhỏ ~một nửa, chất lượng gần như không đổi |
| GPU Offload | **tối đa** | tăng context mà phải đẩy layer ra CPU mới là chỗ chậm thật |

## Môi trường, số dòng, sửa file chịu lỗi, sampling, thống kê

- **Khối môi trường** — system prompt có sẵn cwd, OS, công cụ có trên `PATH` (`python3`, `node`, `cargo`…) và
  cái nào *không* có, nên model không mất bước dò `python`. Tính một lần/phiên (giữ prefix cache).
- **`read_file` đánh số dòng** (`  42| code`) để model trích `file:dòng` chính xác. Nếu model chép cả
  tiền tố vào `edit_file`, nó được tự bỏ đi.
- **`edit_file` chịu lỗi**: không khớp tuyệt đối thì thử khớp bỏ qua thụt lề/khoảng trắng cuối dòng
  (chỉ khi đúng một chỗ khớp, và căn lại thụt lề cho đoạn mới); vẫn không khớp thì trả về các dòng gần giống nhất
  kèm số dòng để model chép lại đúng.
- **Chống lặp** — cùng một tool call (cùng tham số) lần thứ 3 mà file chưa đổi thì kết quả kèm lời nhắc đổi cách.
- **Retry** — lỗi tạm thời (429/502/503/504, đứt kết nối) thử lại tối đa 2 lần.
- **Sampling** — `"sampling": {"temperature": 0.3, "top_p": 0.9}` trong config được gộp vào mọi request chat.
- **Thống kê** — `"stats": true` (hoặc env `MINI_AGENT_STATS=1`) in sau mỗi lượt: số request, tổng prompt/completion
  token, thời gian chờ token đầu (≈ prefill) và tốc độ decode. Số liệu cộng dồn trong cả tiến trình.

## Thinking (model suy luận)

Model reasoning (vd qwen4) tự "nghĩ" trước khi trả lời. mini-agent điều khiển mức nghĩ qua
tham số chuẩn OpenAI `reasoning_effort` — backend không hiểu thì bỏ qua (với LM Studio +
qwen4, `chat_template_kwargs`/`/no_think` bị bỏ qua, chỉ `reasoning_effort` có tác dụng).

| Mức | Khi nào dùng |
|---|---|
| `none` | không nghĩ, nhanh nhất — **dễ sai** khi cần suy luận (đã thử: tính giờ sai) |
| `low` | **khuyên dùng hằng ngày**: đọc/sửa/chạy lệnh, nhanh mà vẫn đúng |
| `medium` | gần với mặc định của model |
| `high` | bug khó, thiết kế — model được phép nghĩ lâu hơn (nó vẫn tự quyết dài ngắn) |
| `default` | không gửi gì, để model tự chọn |

Đặt trong config, cờ `--think low` / env `LLM_THINK`, hoặc đổi giữa chừng bằng `/think low`:

```json
{
  "reasoning_effort": "low",
  "show_thinking": true
}
```

Phần suy nghĩ **in chữ mờ** sau `💭` để bạn biết model đang nghĩ chứ không treo. Không
muốn thấy: `"show_thinking": false` hoặc `/think hide` — khi đó chỉ hiện `💭 đang nghĩ…`
rồi tự xoá khi câu trả lời bắt đầu. Phần suy nghĩ **không lưu vào lịch sử**, nên không làm
đầy context về lâu dài.

## Sub-agent (chạy song song)

Model gọi tool `spawn_agent` để giao một việc cho **sub-agent có context riêng, sạch**.
Sub-agent tự chạy tool-loop của nó rồi chỉ trả **kết quả ngắn** (~200 từ, có `file:dòng`)
về cho agent chính — nhờ vậy context của agent chính nhỏ, nhanh, ít phải lược.

**Nhiều `spawn_agent` trong cùng một lượt trả lời chạy song song**:

```
╭ 3 sub-agent, 3 chạy cùng lúc · context mỗi cái ~9.6k
  [1] tìm route admin        ⚙ read_file {"path":"src/routes.rs"} · 12s
  [2] tóm tắt lỗi cargo build ✓ 41s
  [3] tìm chỗ hash mật khẩu   💭 đang nghĩ · 20s
╰ sub-agent xong · 58s
```

- **Khi nào model giao việc** (system prompt dặn): cần đọc/tìm quá ~3 file; một lệnh in
  output dài mà chỉ cần ý chính (build, test → nhờ sub-agent tóm lỗi kèm `file:dòng`);
  nhiều câu hỏi độc lập → gọi nhiều `spawn_agent` trong một lượt.
- **Sub-agent chỉ đọc**: có `read_file`, `list_dir`, `run_bash` — không `write_file`/
  `edit_file`, không MCP. Sửa code là việc của agent chính, nên các sub-agent chạy song
  song không bao giờ ghi đè nhau. `run_bash` vẫn hỏi xác nhận như thường; câu hỏi của các
  sub-agent được xếp hàng và ghi rõ `[sub-agent 2]`.
- **Ctrl-C** dừng tất cả sub-agent đang chạy (và lệnh của chúng), quay về dấu nhắc.
- Sub-agent không gọi được sub-agent khác (1 cấp). Chạm giới hạn bước thì nó trả báo cáo
  thay vì im lặng. Chỉ dùng được với provider `openai`.

### Bao nhiêu cái cùng lúc — tự tính theo context

Đo trên LM Studio (qwen4, context 32k): các request chạy cùng lúc **chia nhau context đã
load** (2 × 11k chạy được, 4 × 18k thì lỗi *Context size has been exceeded*), và chạy song
song cho **tổng tốc độ cao hơn** (1 request ~44 token/s; 4 request ~88 token/s tổng, mỗi cái
~22). Nên agent tính: phần context còn trống bên cạnh hội thoại chính, chia ~6k trở lên
cho mỗi sub-agent (tối đa 12k), nhiều nhất `parallel_agents` cái:

| Context đã load | Thường được |
|---|---|
| 8k | 1 cái một lúc (lần lượt), mỗi cái dùng cả context |
| 16k | 1–2 cái |
| 32k | 3 cái, mỗi cái ~9k |

Config `"parallel_agents"`: số sub-agent tối đa chạy cùng lúc (mặc định `3`); `1` = luôn
lần lượt; `0` = tắt hẳn sub-agent (model không thấy tool `spawn_agent`).

## MCP (Model Context Protocol)

Nạp thêm tool từ các MCP server ngoài (qua **stdio**). Khai báo trong config:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "mcp": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/cho/phep"]
    },
    "remote": {
      "url": "http://127.0.0.1:3333/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

Hai transport:
- **stdio** — khai báo `command` + `args`: agent spawn subprocess, nói JSON-RPC qua stdin/stdout.
- **HTTP (Streamable HTTP)** — khai báo `url` (+ `headers` tùy chọn): POST JSON-RPC,
  nhận lại `application/json` hoặc SSE, tự quản `Mcp-Session-Id`.

Khi khởi động, agent handshake từng server (`initialize` → `notifications/initialized`
→ `tools/list`), rồi phơi tool cho model dưới tên `<server>__<tool>` (vd
`filesystem__read_file`). Dòng `[mcp: <name> — N tool(s)]` hiện khi nạp. Mỗi lần model
gọi tool MCP sẽ **hỏi xác nhận** (trừ khi `--yolo`); server stdio tự tắt khi thoát.

> Chỉ provider `openai` (có native tools) mới dùng được tool MCP.

## Skills

Đặt các skill (file `.md`) vào `.mini-agent/skills/` (theo project) hoặc
`~/.config/mini-agent/skills/` (toàn cục). Mỗi file có frontmatter tùy chọn:

```markdown
---
name: greet
description: How to greet a user in the house style
---
# Greet skill
When the user asks you to greet them, reply with EXACTLY: ...
```

Khi khởi động, agent chỉ nạp **catalog** (tên + mô tả) vào prompt cho gọn; khi gặp
task khớp, nó tự `read_file` skill đó để lấy hướng dẫn đầy đủ — *progressive
disclosure* giống Claude Code. Dòng `[skills: N]` hiện số skill nạp được.

## Rules / agent files

Khi khởi động, agent tự đọc các file sau trong thư mục hiện tại (nếu có) và nhét vào
system prompt — giống `AGENTS.md` của opencode / `CLAUDE.md` của Claude Code:

1. `AGENTS.md`
2. `.mini-agent/rules.md`
3. `CLAUDE.md`

Dòng `[rules: AGENTS.md]` sẽ hiện khi nạp được.

## Dùng

Chế độ một lệnh (one-shot):

```bash
mini-agent "đọc src/main.rs và tóm tắt nó làm gì"
```

Chế độ tương tác (REPL):

```bash
mini-agent
› tạo file hello.py in ra "hi" rồi chạy thử
```

REPL dùng [reedline](https://crates.io/crates/reedline) (chính line editor của nushell)
nên gõ thoải mái như shell:

- **Dropdown gợi ý (Tab)** — gõ `/` ở đầu dòng rồi **Tab** để hiện menu slash command
  (kèm mô tả từng lệnh); `/think ` + **Tab** ra các mức, `/model ` + **Tab** ra các model
  server đang có; gõ `@` rồi phần tên file rồi **Tab** để hiện menu file trong cwd.
  ↑↓ chọn, Enter chấp nhận.
- **Danh sách chọn** — gõ `/model` hoặc `/think` *không kèm tham số* rồi Enter để mở danh
  sách: ↑↓ chọn, Enter xác nhận, Esc huỷ, gõ chữ để lọc. Danh sách model lấy từ server
  (LM Studio cho biết thêm vision/text, đã load chưa, context), bỏ qua model embedding.
  ```
  Chọn model   ↑↓ chọn · Enter · Esc huỷ · gõ để lọc
  › qwen/qwen4-35b-a3b  vision · đang load · ctx 8k (hiện tại)
    google/gemma-4-12b  text · chưa load · max 128k
  ```
  Chọn model chưa load thì LM Studio tự load khi gửi câu đầu — lần đó sẽ chậm.
- **Kéo thả file** — thả file vào cửa sổ terminal, terminal sẽ dán đường dẫn của nó vào
  dòng đang gõ; gõ tiếp câu hỏi rồi Enter. Mọi đường dẫn **tuyệt đối** (`/…`, `~/…`,
  `file://…`) tới một file có thật đều được đính kèm: **ảnh** (png/jpg/jpeg/gif/webp) gửi
  dạng ảnh, file khác chèn nội dung như `@file`. Đọc được cả 3 kiểu terminal hay dán:
  `My\ File.png` (Terminal.app, iTerm2, Ghostty), `'My File.png'` (VS Code), `file:///…`,
  kể cả tên ảnh chụp màn hình macOS (có dấu cách hẹp U+202F trước AM/PM). Đường dẫn vẫn
  giữ trong câu hỏi để model biết tên file. Mỗi file đính kèm hiện một dòng `[📎 …]`.
- **Dán nhiều dòng** — dán đoạn code/log nhiều dòng thì cả đoạn nằm trong ô nhập
  (bracketed paste), không bị gửi đi từng dòng; Enter để gửi.
- **Lịch sử** — **↑/↓** duyệt lệnh cũ, **Ctrl-R** tìm ngược trong lịch sử. Lưu ở
  `~/.config/mini-agent/history.txt` (1000 dòng), còn giữa các phiên.
- **Phím tắt** — Ctrl-A/E về đầu/cuối dòng, Ctrl-W xoá từ, **Ctrl-D** thoát.
- **Esc Esc — dừng việc đang làm** (như opencode / Claude Code): khi agent đang chạy,
  bấm Esc một lần thì hiện `[Esc lần nữa để dừng]`, bấm lần nữa trong 2 giây thì dừng
  ngay — model đang nghĩ/stream (kể cả lúc server còn đọc prompt dài), lệnh shell đang
  chạy (cả nhóm tiến trình con), sub-agent, hoặc đang chờ câu hỏi `[y/N]` — rồi quay lại
  dấu nhắc để chat tiếp; lịch sử hội thoại vẫn giữ. Phím mũi tên không tính là Esc. Chữ
  gõ trong lúc agent đang chạy được giữ lại và hiện sẵn ở dấu nhắc sau khi xong/dừng.
  - Cách làm: trong lúc một lượt chạy, terminal chuyển sang chế độ *cbreak* (nhận từng
    phím, không echo; Ctrl-C vẫn là SIGINT), một thread đọc phím; câu hỏi y/N tự đọc phím
    và tự echo. Hết lượt thì trả terminal về như cũ cho reedline.
- **Ctrl-C** làm y như Esc Esc (một lần là đủ); khi đang gõ thì xoá dòng. Cả hai đều
  không thoát chương trình, không dừng job chạy nền (`/jobs stop`). (Đừng dùng Ctrl-Z: nó
  chỉ *tạm dừng* agent, tiến trình vẫn còn.)

Trong REPL:

- **`@file`** — nhắc tới file để chèn nội dung vào câu hỏi. Dùng đường dẫn chính xác
  (`@src/main.rs`) hoặc chỉ tên để tìm trong cwd (`@main.rs`, **Tab** để chọn từ dropdown);
  nhiều kết quả thì nó liệt kê để bạn chọn lại.
  ```
  › @Cargo.toml tên package là gì?
  › giải thích @src/main.rs và @README.md
  ```
- **Slash command** (gõ `/` + **Tab** để xem menu) — đổi cấu hình giữa chừng, không cần thoát:
  | Lệnh | Việc |
  |---|---|
  | `/model [name]` | đổi model (không tên: mở danh sách chọn) |
  | `/provider [tên]` | đổi provider (không tham số: liệt kê) |
  | `/base [url]` | đổi base URL |
  | `/yolo` | bật/tắt bỏ xác nhận |
  | `/clear` | xoá lịch sử hội thoại (giữ system prompt) |
  | `/compact` | model ghi chú tiến độ thay cho lịch sử cũ — giải phóng context mà vẫn giữ mạch việc |
  | `/think [none\|low\|medium\|high\|default\|show\|hide]` | mức think / hiện-ẩn phần suy nghĩ (không tham số: mở danh sách chọn) |
  | `/tools` | liệt kê tool đang có |
  | `/img <path> <prompt>` | gửi kèm ảnh |
  | `/help` · `/quit` | trợ giúp · thoát |

Đổi model / backend:

```bash
mini-agent --model qwen2.5-coder:7b --base-url http://localhost:11434/v1 "..."
# hoặc qua env:
export LLM_MODEL=qwen2.5-coder:7b
export LLM_BASE_URL=http://localhost:11434/v1
```

Bỏ xác nhận cho write file / chạy lệnh (cẩn thận):

```bash
mini-agent --yolo "refactor file utils.rs"
```

## Provider

Có 3 provider (`--provider`, mặc định `openai`):

### `openai` — khuyến nghị

Chuẩn OpenAI `/chat/completions`: có `messages`, `tools` native và **streaming**.
Dùng cho Ollama, llama.cpp, vLLM và **LM Studio** (LM Studio hỗ trợ đầy đủ chuẩn này
ngay trên cổng 1234):

```bash
# Ollama (mặc định)
mini-agent "..."

# LM Studio — chỉ cần trỏ base-url sang /v1
mini-agent --base-url http://localhost:1234/v1 --model qwen/qwen4-35b-a3b "..."
```

### `unsloth` — server Unsloth (giao thức OpenAI + API key)

Cùng giao thức với `openai`, kèm mặc định của Unsloth (`http://127.0.0.1:8888/v1`, model
`unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S`) và API key gửi dạng `Authorization: Bearer <key>` ở mọi
request. Đặt key ở một trong ba nơi (ưu tiên từ trên xuống): `--api-key`, config `"api_key"`, hoặc
env `UNSLOTH_API_KEY` (cũng nhận `LLM_API_KEY`). Key không bao giờ được in ra.

Đặt mọi server trong `"providers"` (tên tuỳ ý; tất cả dùng giao thức OpenAI trừ `simple`) và chọn cái
khởi động bằng `"provider"`. Mỗi mục có `base_url`, `model`, `api_key`, `context_tokens` riêng; chuyển bằng
`--provider <tên>` hoặc `/provider <tên>` (Tab để liệt kê). Cách viết cũ (khoá ở cấp trên cùng cộng mục
`"unsloth": {...}`) vẫn dùng được:

```json
{
  "provider": "lmstudio",
  "reasoning_effort": "low",
  "auto_approve": ["write_file", "edit_file"],
  "providers": {
    "lmstudio": { "base_url": "http://localhost:1234/v1", "model": "qwen/qwen4-35b-a3b" },
    "unsloth":  { "api_key": "sk-unsloth-YOUR_KEY", "base_url": "http://127.0.0.1:8888/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S" },
    "splash":   { "base_url": "http://127.0.0.1:8000/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M", "context_tokens": 65536 }
  }
}
```

Nếu `"provider"` cấp trên cùng chính là `"unsloth"` thì các khoá cấp trên dùng trực tiếp (không cần
mục riêng). Các khoá endpoint ở cấp trên không bao giờ bị áp cho provider khác.

```bash
export UNSLOTH_API_KEY=sk-unsloth-KEY_CUA_BAN
mini-agent --provider unsloth "What is Unsloth?"
```

- `model` trong config hoặc `--model` sẽ ghi đè model mặc định của Unsloth.
- Ngân sách context được đọc từ server: `context_length` của model trong `/v1/models` (Unsloth Studio),
  nếu không có thì `/props` (`n_ctx`). Lưu ý đó là mức tối đa của server (vd 200k): lịch sử chỉ bị lược
  khi vượt 70% mức này nên phiên dài sẽ chậm dần. Đặt `"context_tokens": 32768` (hoặc `--context`) để
  agent gọn hơn; giá trị trong config luôn được ưu tiên.
- Trong REPL, `/provider unsloth` đổi cùng lúc base URL, model và key (dùng `base_url`/`model` trong
  config nếu `provider` trong config là `unsloth`, không thì mặc định của Unsloth); `/provider openai`
  đổi ngược lại. Key từ env `UNSLOTH_API_KEY` chỉ được gửi cho provider unsloth; key từ
  `--api-key`/config `"api_key"` được gửi cho provider nào bạn đang dùng. `/base <url>` chỉ đổi URL,
  key đi theo provider chứ không theo URL.

### `simple` — endpoint "responses" của LM Studio

Cho endpoint `/api/v1/chat` (nhận `system_prompt` + một chuỗi `input`, trả `output[]`).
Endpoint này **không có tool/stream native**, nên agent gộp hội thoại thành một chuỗi
và trích tool call từ text (kém ổn định hơn). Chỉ dùng khi cần đúng endpoint đó:

```bash
mini-agent --provider simple --model qwen/qwen4-35b-a3b "..."
# base-url mặc định http://localhost:1234
```

> Với LM Studio, nên dùng `openai` + `/v1` để có tool native + streaming.

## Agent có những tool gì

| Tool         | Việc                                   | Hỏi xác nhận |
|--------------|----------------------------------------|:---:|
| `read_file`  | đọc file text (file lớn: từng phần, `offset`/`limit`) | không |
| `list_dir`   | liệt kê thư mục                        | không |
| `grep`       | tìm theo regex (ripgrep, có fallback `grep`), trả `file:dòng:text`, tối đa 100 dòng | không |
| `glob`       | tìm file theo mẫu tên (`**/*.py`), tối đa 100 kết quả | không |
| `write_file` | tạo/ghi đè file, `append` để ghi nối từng phần; tự tạo thư mục cha (chỉ trong cwd) | **có** |
| `edit_file`  | sửa đoạn `old`→`new` (chỉ trong cwd)    | **có** |
| `run_bash`   | chạy lệnh shell (`bash -lc`), timeout mặc định 120s (`timeout` tối đa 600); `background=true` để chạy nền | **có** |
| `job`        | job chạy nền: `list` · `output` (log cuối) · `stop` | không |

### Lệnh chạy lâu, server, watcher

Trước đây `run_bash` chờ lệnh tự thoát, nên `npm run dev` hay `python -m http.server`
làm agent treo mãi; `server &` cũng treo, vì tiến trình nền vẫn giữ output. Giờ:

- **Timeout** — lệnh thường chạy tối đa 120s (model truyền `timeout` tới 600s cho build
  dài). Hết giờ thì dừng cả lệnh lẫn tiến trình con, model nhận phần output đã có kèm
  lời nhắc dùng `background=true` nếu đó là server.
- **Chạy nền** — `run_bash` với `background=true` khởi động lệnh, chờ 3s rồi trả về
  job id + vài dòng log đầu (lỗi khởi động như cổng bị chiếm sẽ thấy ngay). Model dùng
  tool `job` để đọc log và dừng job; system prompt dặn: chạy server nền → kiểm tra bằng
  `curl` → dừng khi xong (trừ khi bạn muốn giữ) → **kết thúc bằng báo cáo**: đã làm gì, cái
  gì đang chạy (job, cổng), còn gì.
- **`server &` trong lệnh thường** không làm treo nữa; tiến trình nó bỏ lại bị dừng khi lệnh
  xong, model được nhắc dùng `background=true`.
- **Tiến độ** — lệnh chạy quá 1s hiện một dòng mờ `⏳ 12s · <dòng output mới nhất>`, xong
  thì `↳ exit 0 · 4.1s`.
- **Ctrl-C** khi lệnh đang chạy: dừng lệnh đó, quay về dấu nhắc (các tool call còn lại
  trong lượt không chạy). Job chạy nền không bị ảnh hưởng.
- **`/jobs`** — xem job; `/jobs log <id>` xem log; `/jobs stop <id|all>` dừng.
- **Thoát agent** (Ctrl-D, `/quit`, đóng cửa sổ terminal) → mọi job chạy nền bị dừng,
  in ra job nào đã dừng. Không còn server mồ côi chiếm cổng.

Output lệnh ghi vào file log tạm (thư mục `mini-agent-<pid>` trong `$TMPDIR`, xoá khi
thoát), stdout và stderr gộp chung theo đúng thứ tự in ra. Lệnh không đọc được stdin
(lệnh hỏi y/n sẽ nhận EOF thay vì treo chờ).

### Tool call bị cắt (lỗi 500 từ LM Studio)

Với context nhỏ, nếu model định ghi **cả một file lớn trong một lần gọi tool**, câu trả lời
có thể hết chỗ giữa chừng → tham số JSON bị cắt. LM Studio đọc lại tham số của mọi tool
call cũ trong lịch sử, gặp JSON hỏng là trả **500 Internal Server Error** (trang HTML).
mini-agent xử lý như sau:

- Phát hiện tham số hỏng (kèm `finish_reason: "length"`) → **không chạy** tool, in
  `⚙ run_bash(…) — tham số bị cắt vì hết chỗ, không chạy`.
- Lưu tham số trong lịch sử thành `{}` hợp lệ → request sau không còn 500.
- Báo lại model còn ~bao nhiêu token cho một câu trả lời và bảo ghi theo từng phần
  (`write_file`, rồi `write_file` với `append=true`). System prompt cũng dặn trước điều này
  cho file dài hơn ~150 dòng.

Nếu vẫn gặp lỗi HTTP 500 dạng trang HTML, nguyên nhân thật nằm trong log của LM Studio
(**Developer → Logs**).

### An toàn khi ghi file

`write_file` và `edit_file` **chỉ ghi được trong thư mục hiện tại** — đường dẫn tuyệt đối
hay `..` thoát ra ngoài đều bị chặn. `edit_file` yêu cầu `old` khớp chính xác và (trừ khi
`replace_all`) xuất hiện đúng một lần, nên sửa có chủ đích thay vì ghi đè cả file.

> ⚠️ Lưu ý: `run_bash` **không** bị giới hạn cwd — nó chạy lệnh shell bất kỳ. Lớp chặn
> cho bash là bước **hỏi xác nhận** trước mỗi lệnh; `--yolo` bỏ qua xác nhận này, nên chỉ
> dùng `--yolo` khi bạn tin tưởng model + task.

### Trao quyền (bớt bị hỏi)

Mỗi lần hỏi có 3 lựa chọn: `y` (cho phép lần này) · `N` (từ chối) · **`a` (always —
cho phép loại tool đó đến hết phiên)**. Bấm `a` một lần cho `run_bash` là nó thôi hỏi
bash cho tới khi bạn thoát.

Muốn duyệt sẵn ngay từ đầu, thêm `auto_approve` vào config:

```json
{ "...": "...", "auto_approve": ["write_file", "edit_file"] }
```

- `write_file`, `edit_file` — an toàn để tự duyệt (đã khoá trong cwd).
- Thêm `"run_bash"` nếu muốn không bị hỏi lệnh shell — **kém an toàn**, cân nhắc.
- `--yolo` = duyệt tất cả cho một lần chạy (mạnh tay nhất).

Mỗi phiên mới lại hỏi lại từ đầu (trừ những gì trong `auto_approve`) — mặc định an toàn.

## Vòng lặp hoạt động

1. Gửi hội thoại + danh sách tool tới `/chat/completions` với `stream: true`.
2. Đọc SSE: in text ra ngay khi token về, đồng thời gom dần `tool_calls`.
3. Nếu có `tool_calls` → chạy từng tool → đẩy kết quả lại → lặp.
4. Nếu chỉ có text → lượt kết thúc (text đã in realtime).

## So với opencode — có / chưa có

| Tính năng | mini-agent | Ghi chú |
|---|:---:|---|
| Tool calling (read/write/bash…) | ✅ | native OpenAI + fallback text |
| Streaming realtime | ✅ | provider `openai` |
| Rules / agent files | ✅ | `AGENTS.md`, `CLAUDE.md`, `.mini-agent/rules.md` |
| Skills (progressive disclosure) | ✅ | `.mini-agent/skills/*.md` + global |
| File config | ✅ | `~/.config/mini-agent/config.json` |
| Cài global | ✅ | `cargo install --path .` |
| Nhiều provider | ✅ | `openai`, `simple`, `unsloth`, tự đặt qua `"providers"`; `/provider` để chuyển |
| Gửi ảnh (vision) | ✅ | `--image` / `/img`, cần model vision |
| MCP (stdio + HTTP) | ✅ | nạp tool từ server ngoài, `<server>__<tool>` |
| Sub-agent | ✅ | `spawn_agent`, context riêng, chạy song song theo context, chỉ đọc |
| REPL: `@file` + slash commands | ✅ | chèn file, `/model` `/clear` `/tools`… |
| Dropdown gợi ý khi gõ (Tab) | ✅ | `reedline` — menu `@file` / `/cmd` / giá trị `/think` `/model`, có mô tả |
| Danh sách chọn model / think | ✅ | `/model`, `/think` không tham số — ↑↓ Enter, gõ để lọc (`crossterm`) |
| Kéo thả file / ảnh | ✅ | nhận đường dẫn terminal dán vào; ảnh lớn tự thu nhỏ |
| Lịch sử lệnh REPL | ✅ | `reedline` — ↑↓, Ctrl-R, lưu ra file |
| Ctrl-C huỷ khi đang stream | ✅ | SIGINT cắt lượt trả lời hoặc lệnh đang chạy, không thoát app |
| Esc Esc dừng lượt đang chạy | ✅ | cbreak + thread đọc phím; quay về dấu nhắc, giữ chữ đã gõ |
| Lệnh chạy lâu / server | ✅ | timeout, `background=true` + tool `job`, `/jobs`, dừng hết khi thoát |
| Quản lý context | ✅ | tự dò ngân sách, giới hạn tool output, lược theo đợt, ghi chú tiến độ khi đầy, `/compact` |
| Mức think + hiện suy nghĩ | ✅ | `reasoning_effort`, `/think`, chữ mờ `💭` |

## Hướng mở rộng tiếp

- **Thêm tool**: `grep`, `apply_patch` (sửa theo diff thay vì ghi đè cả file), `glob`.
- **Lưu/khôi phục phiên**: lưu cả hội thoại ra file để `--resume` sau (hiện mới lưu lịch sử dòng gõ).
- **An toàn**: whitelist/blacklist lệnh shell (hiện `run_bash` chưa giới hạn cwd).

Toàn bộ logic nằm trong `src/main.rs` — đọc từ trên xuống là hiểu.

## License

[MIT](LICENSE)
