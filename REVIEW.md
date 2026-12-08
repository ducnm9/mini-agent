# Báo cáo đánh giá mini-agent (so với opencode, bài học từ Claude Code)

Ngày: 2026-12-08 · Người đánh giá: góc nhìn Senior AI Engineer

## 0. Tóm tắt (đọc phần này là đủ)

- **mini-agent làm đúng việc nó sinh ra để làm**: chạy tốt với LLM local. Trên cùng model và cùng task, nó **nhanh hơn opencode 1,5–3 lần** và dùng **ít hơn 7 lần token cố định mỗi request**. Cả hai đều cho kết quả đúng (pytest xanh).
- Lợi thế đó đến gần như hoàn toàn từ **một quyết định thiết kế**: giữ prompt + tool nhỏ (1,4k token so với 9,7k) và quản lý context chủ động.
- Điểm yếu thật: thiếu **tool tìm kiếm chuyên dụng** (`grep`/`glob`), `read_file` **không đánh số dòng** (đã thấy hậu quả: trích `file:line` lệch), **không có khối thông tin môi trường** (model mất 3 bước đi dò `python`), `edit_file` chỉ khớp tuyệt đối, chưa có sampling params, không lưu/khôi phục phiên, không có undo.
- Hướng đi: **đừng chạy theo độ rộng tính năng của opencode/Claude Code**. Học cái giúp *giảm số bước và số token*: plan mode, todo, hook verify, grep/glob, deferred tools. Đề xuất cụ thể ở mục 4–5.

> ⚠️ Giới hạn của phép đo: mỗi cấu hình chạy **1 lần** (n=1), một model (`qwen/qwen4-35b-a3b` Q4_K_M, LM Studio, context 32k, M1 Max 64GB), task Python nhỏ. Đủ để thấy xu hướng và chênh lệch lớn, **chưa đủ để kết luận thống kê**. Phần về Claude Code dựa trên hiểu biết về sản phẩm, **không đo**.

---

## 1. Cách đo

Fixture: package Python nhỏ (`shop/`: `pricing.py`, `cart.py`, `report.py` + `test_cart.py`) có 1 bug (`pct / 10` thay vì `/ 100`).

- mini-agent: `target/release/mini-agent --yolo "<task>"` với `~/.config/mini-agent/config.json` của bạn (`reasoning_effort: low`).
- opencode v2.4.1: `opencode run -m lms/qwen/qwen4-35b-a3b` với **config cô lập** (`XDG_CONFIG_HOME` riêng). Lần chạy đầu bằng config global của bạn bị plugin *oh-my-opencode (orchestrator)* làm nhiễu (396s) nên **loại bỏ**.
- Proxy Python ghi lại mọi request để đo kích thước prompt và `usage` do LM Studio trả về.

## 2. Kết quả đo

### 2.1 Thời gian và độ đúng

| Task | mini-agent | opencode | Kết quả |
|---|---|---|---|
| T1: chạy test, tìm và sửa bug | **29 s**, 3/3 pass | 62 s, 3/3 pass | cả hai đúng |
| T2: thêm `Cart.remove`, dòng `Subtotal`, 3 test mới, tự sửa bug còn lại | **40 s** (13 tool call), 6/6 pass | 128 s, 6/6 pass | cả hai đúng; opencode viết nhiều test hơn (+26 dòng so với +19) |
| T3 (chỉ mini-agent): tìm logic compact trong `main.rs` 3,5k dòng, `--context 8192` | 30 s | — | đúng logic và ngưỡng 70/60/90%, **số dòng lệch ~7** |

### 2.2 Overhead prompt (đo thật từ `usage.prompt_tokens`)

| | mini-agent | opencode |
|---|---|---|
| Request đầu tiên | **1.427 token** | **9.730 token** |
| System prompt | 1,6k ký tự | 20,5k ký tự |
| Tool schema | 7 tool, 3,8k ký tự | 14 tool, 18,4k ký tự |
| Sau ~7 bước (task T1) | 2.335 token | 12.220 token |
| Request phụ | không | có 1 request sinh tiêu đề phiên (489 token) |
| `reasoning_effort` | gửi `low` | không gửi |

**Ý nghĩa**: ở context 8k–16k (mức hợp lý để model nhanh), opencode **mất 60–100% ngân sách chỉ cho phần cố định**; mini-agent mất ~10–17%. Mỗi bước còn phải prefill lại phần chưa cache, nên chênh lệch thời gian ở bảng 2.1 phần lớn đến từ đây (cộng thêm opencode có xu hướng nghĩ nhiều hơn vì không giới hạn effort: có bước ~400 reasoning token).

## 3. Nhận xét mini-agent

### Điểm mạnh (giữ nguyên)
1. **Prompt/tool tối giản** — đo được, xem 2.2.
2. **Quản lý context 3 lớp**: cắt kết quả tool, lược lịch sử theo đợt (giữ prefix cho cache), ghi chú tiến độ khi vẫn đầy, kèm hiệu chỉnh token theo `prompt_tokens` thật. Tốt hơn hẳn mặc định của các agent “thân cloud”.
3. **Sub-agent tự tính số lượng theo context còn trống** + phát hiện server chia sẻ KV giữa các request. Hiếm thấy ở agent khác.
4. **Xử lý tool call bị cắt** (`finish_reason: length`, thay bằng `{}` để khỏi dính 500 của LM Studio). Đúng loại lỗi chỉ gặp với local.
5. `reasoning_effort` có thể điều khiển; job nền + timeout + Esc Esc đều chắc tay; một binary Rust, khởi động tức thì.

### Điểm yếu (có bằng chứng)

| # | Vấn đề | Bằng chứng | Mức |
|---|---|---|---|
| 1 | **Không có khối môi trường** (OS, cwd, python/node có không, git) | T1: model chạy `python`, `python3`, rồi dò `python3.11` trong 3–4 bước trước khi đọc code (~10 s lãng phí) | Cao |
| 2 | **`read_file` không đánh số dòng** | T3: trích `file:line` lệch ~7 dòng (thực tế `2271`, model nói `2264`). Mã `read_file_part` (src/main.rs:2029) trả text trơn | Cao |
| 3 | **Không có `grep`/`glob` chuyên dụng**; model tự viết `grep`/`sed -n` qua `run_bash` | T3: tất cả khám phá đi qua `run_bash`; không `--yolo` thì mỗi lần hỏi `[y/N]` | Cao |
| 4 | `edit_file` chỉ khớp **tuyệt đối** | model local hay sai khoảng trắng/xuống dòng; lỗi chỉ báo “not found”, không gợi ý đoạn gần giống | Trung bình |
| 5 | Không có sampling params (`temperature`, `top_p`, `min_p`…) | `grep temperature src/main.rs` = 0 | Trung bình |
| 6 | Không lưu/khôi phục phiên, không undo/checkpoint | README tự ghi là chưa có | Trung bình |
| 7 | Không có chống lặp (cùng một tool call lặp lại) và không retry/backoff khi server lỗi | `grep retry` = 0 | Trung bình |
| 8 | Không có todo/plan | model dễ lạc hướng ở việc nhiều bước, đặc biệt sau mỗi lần compact | Trung bình |
| 9 | `run_bash` không sandbox, không allowlist theo mẫu lệnh | README tự nhắc; chỉ có y/N hoặc `--yolo` (all-or-nothing) | Trung bình (an toàn) |
| 10 | Toàn bộ trong 1 file 3,5k dòng | khó bảo trì khi thêm tính năng | Thấp, nhưng sẽ đau |

## 4. So sánh với opencode

| Khía cạnh | mini-agent | opencode | Ai thắng khi dùng LLM local |
|---|---|---|---|
| Overhead prompt | 1,4k | 9,7k | **mini-agent** (rõ rệt) |
| Tốc độ/bước | nhanh | chậm hơn 1,5–3× (đo) | **mini-agent** |
| Quản lý context nhỏ | chủ động, 3 lớp | thiên về “compact khi tràn” | **mini-agent** |
| Kiểm soát reasoning | có | không gửi mặc định | **mini-agent** |
| Tool tìm kiếm (grep/glob/patch) | thiếu | đủ | opencode |
| LSP/diagnostics sau khi sửa | không | có | opencode |
| Phiên, resume, undo/snapshot | không | có | opencode |
| Chế độ plan/build, agent tuỳ chỉnh | không | có | opencode |
| Nhiều provider, plugin, TUI | ít | nhiều | opencode |
| Cấp quyền chi tiết theo mẫu | y/N/always | có | opencode |
| Cài đặt/khởi động | 1 binary Rust | Node/Bun, nặng hơn | **mini-agent** |

**Kết luận**: opencode hơn về *độ rộng* (tích hợp, tiện nghi); mini-agent hơn về *hiệu quả trên tài nguyên hạn chế*. Đó là chỗ nên đứng, đừng cố đuổi hết tính năng của opencode.

## 5. Nên học gì từ Claude Code (chọn lọc cho local LLM)

Chỉ giữ những thứ **giảm số bước hoặc số token**, bỏ phần chỉ tốt cho model lớn.

1. **Plan mode (chỉ đọc → duyệt → mới sửa)** — model nhỏ hay lao vào sửa sớm. Pha plan chỉ cho tool đọc, có thể nâng `reasoning_effort` lên `high`; pha thực thi dùng `low`/`none`.
2. **Todo/checklist, nhắc lại ở đuôi context** — là “neo chú ý” rẻ nhất cho model nhỏ, sống sót qua compact (đưa vào ghi chú tiến độ).
3. **Tool tìm kiếm chuyên dụng** (`grep`, `glob`) **tự duyệt, output giới hạn, có số dòng** — giảm token model phải sinh cho câu lệnh shell, và hết câu hỏi y/N cho thao tác chỉ-đọc.
4. **Read-before-edit** (từ chối sửa file chưa đọc) + lỗi `edit_file` trả về *đoạn gần giống nhất* — cắt vòng thử-sai của model nhỏ.
5. **Hooks** (chạy test/lint sau khi sửa, cấu hình trong config) — việc xác minh trở thành **xác định**, không phụ thuộc model nhớ chạy; chỉ trả đuôi lỗi đã nén.
6. **Quyền theo mẫu** (`run_bash(git diff*)`, `run_bash(pytest*)` tự duyệt) — thay all-or-nothing.
7. **System-reminder chèn ở cuối** thay vì sửa đầu prompt — giữ prefix ổn định để KV cache còn tác dụng (mini-agent đã hiểu nguyên lý này ở phần lược lịch sử).
8. **Tải tool theo nhu cầu (deferred tools)** — khi gắn nhiều MCP, đừng nhét hết schema vào mỗi request; chỉ phơi tên, nạp schema khi cần. Đây là cách giữ lợi thế “1,4k token” khi mở rộng.
9. **Resume phiên + rewind/checkpoint** (có thể dựa `git stash`/commit tạm trong thư mục làm việc).

Không cần học: UI/IDE tích hợp, đa-agent phức tạp, prompt dài kiểu mô tả hành vi — chúng ăn context mà model local không tận dụng được.

## 6. Flow tối ưu để vắt kiệt giới hạn của LLM local

Các giới hạn thật và cách đáp lại:

| Giới hạn | Hiện tượng | Đề xuất flow |
|---|---|---|
| **Cửa sổ context** | quên việc, compact nhiều | Profile theo ngân sách: ≤8k = tool tối thiểu, không sub-agent; 16–32k = đầy đủ; ≥64k = nới ngưỡng lược. Todo + ghi chú tiến độ có cấu trúc |
| **Prefill chậm** (đọc prompt dài) | mỗi bước tốn giây | Giữ **prefix bất biến** (system, tool, khối môi trường tĩnh); mọi thứ động thêm vào **đuôi**; không sửa tin nhắn cũ ngoài đợt lược. Hiển thị `prefill ms` / `tok/s` để chỉnh |
| **Decode chậm + token nghĩ tốn** | `high` nghĩ rất lâu | **Nghĩ thích ứng**: mặc định `low`; leo thang `high` đúng 1 bước sau 2 lần tool/test lỗi liên tiếp; `none` cho sửa cơ học (đổi tên, thêm dòng) |
| **Chia sẻ KV khi chạy song song** (đã đo: 1 request ~44 tok/s, 4 request ~88 tok/s tổng) | song song vẫn lợi tổng thông lượng | Dùng slot rảnh cho **khám phá chỉ-đọc song song** trong pha plan; giữ giới hạn theo context như hiện tại |
| **Tool call kém tin cậy** | JSON hỏng, tham số sai | (a) `edit_file` khớp mờ + gợi ý; (b) **chống lặp**: cùng tool+tham số 3 lần → chèn nhắc nhở/đổi chiến thuật; (c) nếu backend hỗ trợ (llama.cpp), dùng **grammar/JSON-schema ràng buộc**; (d) tự sửa lỗi cú pháp JSON phổ biến |
| **Model nhỏ, ý kiến kém** | sai logic nhẹ | Hook verify bắt buộc sau sửa; kết quả test nén (chỉ lỗi + `file:line`) trả về thẳng, **không qua sub-agent** (sub-agent tốn thêm prefill) |
| **RAM giới hạn** | chỉ 1 model lớn | Định tuyến `small_model` (vd `qwen2.5-coder:3b` bạn đã có) cho **ghi chú tiến độ, tóm tắt, sinh tiêu đề**; model lớn chỉ cho suy luận chính. 37 GB + 2 GB vẫn lọt 64 GB |
| **Khám phá lặp lại mỗi phiên** | tốn bước đọc/tìm | **Repo map** lưu đĩa (ctags/tree-sitter, ~500 token: file → ký hiệu chính), nạp ở đầu phiên thay cho nhiều bước `list_dir`/`grep` |
| **Sampling** | lặp, trôi nội dung | Cấu hình `temperature`/`top_p`/`min_p`/`repeat_penalty` theo từng model (config theo model, có mặc định an toàn: temp thấp ~0,2–0,6 theo khuyến nghị của model card) |

### Vòng lặp đề xuất

```
[khởi động]  dò context + profile → nạp khối môi trường tĩnh + repo map + rules/skills (catalog)
[plan]       effort=high · chỉ tool đọc · grep/glob tự duyệt · (song song nếu còn KV) → todo
[act]        effort=low/none · edit (khớp mờ) → hook verify tự động (nén) → nếu lỗi: leo effort 1 bước
[giữ context] lược theo đợt → ghi chú có cấu trúc (todo + phát hiện + bước tiếp) bằng small_model
[kết]        báo cáo ngắn + checkpoint (git) + lưu phiên để --resume
```

## 7. Lộ trình ưu tiên

**P0 (1–2 ngày, lợi nhất, rủi ro thấp)** — sửa đúng những lỗi đã đo được
1. Khối môi trường tĩnh trong system prompt (OS, cwd, `python3`/`node`/`cargo` có hay không, đang trong git repo không).
2. `read_file` trả về **có số dòng** (kiểu `   42│ ...`); `grep`/`glob` chuyên dụng, tự duyệt, output giới hạn, có số dòng.
3. `edit_file`: khi không khớp, trả về đoạn gần giống nhất; thử khớp bỏ qua khác biệt khoảng trắng.
4. Sampling params trong config + chống lặp tool call + retry/backoff với lỗi 5xx.
5. Hiển thị thống kê mỗi lượt: `prompt_tokens`, thời gian prefill, tok/s decode (để mọi tối ưu sau này **đo được**).

**P1 (vài ngày)**
6. Plan mode + todo (đưa vào ghi chú tiến độ).
7. Hook verify sau sửa; quyền theo mẫu lệnh.
8. `--resume` (lưu hội thoại JSON) + checkpoint bằng git.
9. `small_model` cho tóm tắt/ghi chú.
10. Chia `main.rs` thành module (không đổi hành vi) trước khi thêm 6–9.

**P2 (khi cần)**
11. Repo map; nghĩ thích ứng; grammar-constrained tool args; deferred tool schemas cho MCP.

## 8. Việc nên làm tiếp để kết luận chắc hơn

- Bộ benchmark ~10 task (sửa bug, thêm tính năng, refactor, đọc hiểu repo lớn, task cần >1 lần compact), chạy mỗi cấu hình ≥3 lần, ghi thời gian, số bước, token, pass/fail. Hiện chỉ có 3 phép đo.
- So sánh thêm 1–2 model khác (vd `qwen2.5-coder:3b` trên Ollama: model 3B sẽ lộ rõ điểm yếu tool-call mà 35B-A3B che đi).
- Đo tác động *riêng* của từng P0 bằng A/B (ví dụ: có/không khối môi trường: kỳ vọng bớt 3 bước ở T1).

---

## 9. Kết quả nâng cấp P0: đo trước/sau

Đã cài: khối môi trường, `read_file` có số dòng, tool `grep`/`glob` (tự duyệt, có mặt cả trong sub-agent), `edit_file` khớp mờ + gợi ý dòng gần giống, sampling trong config, chống lặp tool call, retry lỗi tạm thời, thống kê (`"stats": true`). 6 unit test mới đều đạt.

**Cách đo**: cùng model `qwen4-35b-a3b`, mỗi cặp trước/sau chạy xen kẽ, số token lấy từ `usage` của LM Studio qua proxy. "Điểm" = kiểm tra khách quan (pytest xanh + thay đổi đúng; với T5 là trích đúng số dòng ±1). n=6 cho T1/T2, n=3 cho T3–T5.

| Task | Thời gian trung vị (trước → sau) | Số request | Prompt token | Điểm |
|---|---|---|---|---|
| T1 sửa bug | 14,9 s → 16,9 s | 6,7 → 5,8 | 12,4k → 14,1k | 1,0 → 1,0 |
| T2 thêm tính năng + test | 32,3 s → 35,4 s | 8,7 → 7,3 | 20,0k → 21,2k | 1,0 → 1,0 |
| T3 tìm 3 số dòng | 3,8 s → 4,3 s | 2,0 → 3,0 | 3,1k → 6,3k | 1,0 → 1,0 |
| **T4 đổi tên hàm xuyên 7 file** | **24,3 s → 10,0 s** | **7,0 → 4,0** | **16,8k → 8,9k** | 1,0 → 1,0 |
| T5 đọc code, trích dòng | 21,7 s → 23,3 s | 4,7 → 5,0 | 10,7k → 14,2k | 1,0 → 1,0 |

Overhead cố định (request đầu): **1.416 → 1.798 token (+382)**: từ khối môi trường, 2 tool mới và đoạn hướng dẫn trong prompt.

### Đọc kết quả một cách trung thực

- **Thắng rõ ở việc nhiều file (T4)**: nhanh hơn 2,4 lần, ít hơn một nửa token. `grep` thay cho chuỗi `run_bash`/`sed`/`cat` nhiều bước.
- **Khối môi trường có tác dụng**: số request ở T1 và T2 giảm ~1 (bớt bước dò `python`), nhưng **không đủ bù** cho +382 token cố định, nên thời gian T1/T2/T5 **không cải thiện, thậm chí chậm hơn ~5–15%** (trong vùng nhiễu: có lần T2 dao động 31–67 s).
- **T3/T5 trích dòng**: bản cũ cũng đúng 100% ở lần đo này. Lần trích lệch ~7 dòng ở mục 3 là hiện tượng *thỉnh thoảng*, không tái hiện được với n=3. Số dòng trong `read_file` là bảo hiểm chống lỗi đó, **chưa chứng minh được bằng số liệu** với model 35B.
- **Model nhỏ**: thử `qwen2.5-coder:3b` (Ollama): **0 điểm ở cả hai bản** trên mọi task, nên không đo được gì. 3B dưới ngưỡng dùng được cho agent coding này. Cần model cỡ ≥7B để kiểm chứng giả thuyết “cải tiến giúp model yếu nhiều hơn”.
- **Chưa đo riêng**: retry, chống lặp, sampling (không có tình huống nào trong bộ test kích hoạt). Chúng được cài nhưng hiệu quả chưa có bằng chứng.
- Phát hiện thêm: với Ollama và model không có thinking, cấu hình `reasoning_effort` làm request lỗi 400 (`does not support thinking`); phải dùng `--think default`. Nên xử lý: thử lại không có `reasoning_effort` khi gặp lỗi này.

### Việc nên làm tiếp (rút từ số liệu)

1. Rút gọn 382 token mới (mô tả tool và prompt) để T1/T2 không bị chậm; cân nhắc chỉ nạp `glob` khi cần.
2. Tự bỏ `reasoning_effort` khi backend báo “does not support thinking”.
3. Mở rộng bộ benchmark: nhiều task nhiều file (nơi `grep` thắng), model 7–14B, n≥5.

---

## 10. Giảm overhead: kết quả

Viết lại gọn system prompt, mô tả 9 tool (bỏ mô tả tham số hiển nhiên) và khối môi trường (`Env: cwd=…; macos; git repo; PATH has: …; missing: …`). Hành vi hướng dẫn giữ nguyên.

| | Bản gốc | Sau P0 | Sau khi giảm |
|---|---|---|---|
| Số tool | 7 | 9 | 9 |
| System prompt | 1,6k ký tự | 2,0k | **1,1k** |
| Tool schema | 3,8k ký tự | 4,7k | **3,4k** |
| Prompt token request đầu | 1.416 | 1.798 | **1.331** |

Benchmark lại (qwen4-35b-a3b, xen kẽ trước/sau, n=4 mỗi ô, trung vị):

| Task | Thời gian trước → sau | Request | Prompt token | Đúng |
|---|---|---|---|---|
| T1 sửa bug | 15,7 → 17,1 s | 6,2 → 6,5 | 11,7k → 12,5k | 100% → 100% |
| T2 thêm tính năng + test | 41,8 → 36,3 s | 8,8 → 7,0 | 20,4k → 16,0k | 100% → 100% |
| T4 đổi tên hàm 7 file | 21,6 → 9,8 s | 7,0 → 3,8 | 16,2k → 6,6k | 100% → 100% |
| T5 đọc code, trích dòng | 29,5 → 25,3 s | 5,2 → 4,5 | 12,1k → 9,9k | **88% → 100%** |
| **Tổng** | **439 s → 356 s (−19%)** | | **242k → 180k (−26%)** | 97% → 100% |

Đọc kết quả: giờ bản mới nhanh hơn hoặc ngang ở mọi task; T1 vẫn chậm hơn ~1 s (trong nhiễu, n=4). T5 lần này bản cũ có 1/4 lần trích lệch dòng còn bản mới 4/4 đúng, khớp giả thuyết về số dòng trong `read_file`, nhưng n nhỏ nên chỉ là dấu hiệu, chưa phải bằng chứng.
