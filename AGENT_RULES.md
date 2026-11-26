# AGENT_RULES.md — AgentTheme Studio (Ultra-Lightweight Edition)

Tài liệu này là **luật cứng (Hard Constraints)** bắt buộc mọi Sub-Agent phải tuân thủ khi thiết kế, viết code hoặc review trong dự án **AgentTheme Studio**. Mọi PR/commit vi phạm các quy tắc dưới đây đều bị từ chối.

---

## 1. Nguyên tắc bất khả xâm phạm (Non-Negotiables)

1. **ZERO-TOUCH `app.asar`:**
   - **CẤM** đọc, giải nén, sửa đổi, ghi đè hoặc đóng gói lại file `app.asar` hoặc bất kỳ file nhị phân/tài nguyên nào nằm trong thư mục cài đặt của app đích (Google Antigravity).
   - Mọi can thiệp giao diện chỉ được thực hiện trong RAM thông qua **Chromium DevTools Protocol (CDP)**.
2. **ZERO-IDLE OVERHEAD & MULTI-CALL BINARY:**
   - Không tạo background daemon/service chạy ngầm liên tục để theo dõi app.
   - Đóng gói toàn bộ thành **1 Multi-call Binary duy nhất** (`agent-theme.exe`), phân nhánh hành vi bằng cờ dòng lệnh:
     - `agent-theme.exe --mcp`: Chạy MCP Server qua `stdio`.
     - `agent-theme.exe --shim <app_path>`: Khởi chạy app đích kèm `--remote-debugging-port` → bơm CSS/Script qua CDP → **tự thoát (`exit(0)`) ngay lập tức**.
3. **CẤM `backdrop-filter: blur()` THỜI GIAN THỰC:**
   - Tuyệt đối không dùng `backdrop-filter` hoặc `filter: blur()` trên ảnh nền toàn cục trong file CSS xuất ra.
   - Mọi hiệu ứng làm mờ và lớp phủ Sáng/Mờ/Tối phải được **tiền xử lý (pre-bake)** bằng Rust trong `image-engine`.

---

## 2. Chuẩn Code Rust & Tối ưu Hiệu năng (Performance & Binary Size)

- **CẤM Async Runtime nặng (`tokio`, `async-std`, `reqwest`, `hyper`):**
  - Toàn bộ giao tiếp `stdio` (MCP) và WebSocket (CDP) bắt buộc dùng **Blocking / Sync I/O thuần** (`std::io`, `std::net::TcpStream`, `tungstenite` bản sync).
  - Mục tiêu: Binary release `< 3MB`, khởi động `< 5ms`, tiêu thụ RAM `< 5MB`.
- **Cấu hình `[profile.release]` bắt buộc trong `Cargo.toml` gốc:**
  ```toml
  [profile.release]
  opt-level = "z"
  lto = "fat"
  codegen-units = 1
  strip = true
  panic = "abort"
  ```
- **Image Engine siêu tốc (`< 30ms`):**
  - **Downscale-Before-Blur:** Dùng `fast_image_resize` (SIMD) thu nhỏ ảnh xuống 1/4 kích thước (khoảng `960x540`) **trước** khi làm mờ.
  - **Thuật toán Blur O(1):** Dùng **StackBlur** (crate `fastblur`) thay cho Gaussian Blur 2D truyền thống.
  - **Định dạng xuất thông minh:** Dùng `zune-jpeg` khi đang preview/kéo thanh trượt trong Drawer để đạt độ trễ cực thấp; chỉ nén `.webp` khi lưu preset cố định.
- **Caching 0ms bằng `blake3`:**
  - Mọi ảnh sau khi pre-bake phải được lưu tại `~/.agent-theme/cache/` với khóa băm `blake3(raw_image_bytes + lighting_mode + blur_radius)`.
  - Nếu file cache đã tồn tại, **bỏ qua toàn bộ bước xử lý ảnh** và trả về đường dẫn ngay lập tức (`0ms`).
- **Error Handling & Stdio Hygiene:**
  - **CẤM** dùng `.unwrap()` và `.expect()` trong code production (chỉ dùng trong `#[cfg(test)]`). Dùng `thiserror` cho thư viện và `anyhow` cho binary.
  - **TUYỆT ĐỐI CẤM** `println!()` / `print!()` trong toàn bộ workspace để tránh hỏng luồng JSON-RPC `stdout` của MCP. Mọi log phải ghi ra `stderr` qua `tracing` hoặc `eprintln!`.
  - Hỗ trợ đường dẫn Windows chuẩn (`std::path::PathBuf`), không hardcode dấu `/` hoặc `C:\`.

---

## 3. Quy tắc CSS Scoping & Bảo vệ vùng đọc (Protected Zones)

Mọi file CSS sinh ra bởi `css-compiler` phải tuân thủ nghiêm ngặt mô hình **3 lớp (3-Layer Architecture)**:

1. **Lớp 0 — Global Canvas:** Áp ảnh nền đã pre-bake vào `body` / `#root` với `background-size: cover; background-attachment: fixed;`.
2. **Lớp 1 — Navigation & Chrome:** Sidebar, thanh tiêu đề, ô nhập prompt dùng nền bán trong suốt có pha màu tint trích xuất từ ảnh (`rgba(..., 0.55 - 0.75)`).
3. **Lớp 2 — Vùng bảo vệ tuyệt đối (Protected Zones):**
   - **Khung tin nhắn Chat:** Có biến CSS riêng `--ats-chat-opacity` (mặc định `0.90`–`0.95`) để người dùng chỉnh độc lập.
   - **Code Block & Syntax Highlighting:** Bắt buộc cách ly và khóa cứng bằng bộ chọn loại trừ:
     ```css
     :not(pre):not(code):not([class*="hljs"]):not([class*="shiki"]):not([class*="cm-"])
     ```
   - **CẤM** ghi đè màu chữ bên trong `pre`, `code`, thẻ token syntax hoặc khối Code Diff (màu xanh thêm / đỏ xóa) bằng màu accent trích xuất từ ảnh nền.
   - **Chống Obfuscation:** Ưu tiên ghi đè CSS Custom Properties ở `:root` và dùng thuộc tính ngữ nghĩa (`[data-testid]`, `[role]`, `pre`, `code`). Không phụ thuộc vào tên class hash ngẫu nhiên của Tailwind/React.
   - **Độ tương phản:** Màu chữ sinh tự động trên nền `dark`, `frosted`, `light` phải đạt chuẩn tối thiểu **WCAG AA (≥ 4.5:1)**.

---

## 4. Quy tắc CDP Bridge & Shadow DOM Settings Drawer

- **CẤM bơm ảnh Base64 qua CDP:**
  - Không nhúng chuỗi `data:image/...;base64,...` trực tiếp vào thẻ `<style>` gửi qua WebSocket CDP. Phải trỏ trực tiếp tới file ảnh tĩnh đã cache trong `~/.agent-theme/cache/` để tránh khựng luồng render của Chromium.
- **Auto-Discovery đa ứng dụng:**
  - `cdp-bridge` hỗ trợ quét nhanh dải cổng debug cục bộ (ví dụ `9222..=9230`) để có thể áp theme đồng bộ cho nhiều AI Agent Desktop đang mở song song.
- **Cô lập tuyệt đối bằng Shadow DOM:**
  - Floating Settings Drawer tiêm vào Electron bắt buộc gắn vào host element riêng (`<agent-theme-studio-root>`) với `attachShadow({ mode: 'open' })`.
  - Viết bằng **HTML/CSS/Vanilla JS thuần** (nhúng vào binary qua `include_str!`), không dùng React/Vue/bundler.
- **Idempotency & Reset tức thì:**
  - Mọi thẻ `<style>` bơm qua CDP phải có ID cố định (`id="ats-injected-theme"`), cập nhật đè lên node cũ chứ không tạo trùng lặp.
  - `reset_theme()` phải xóa sạch thẻ `<style id="ats-injected-theme">` và trạng thái trong `~/.agent-theme/active.json` mà không cần khởi động lại app.

---

## 5. Quy tắc phối hợp Sub-Agent & Nghiệm thu (Definition of Done)

- **Phạm vi thay đổi:** Chỉ chỉnh sửa các file thuộc crate/module được Orchestrator giao. Không tự ý đổi schema MCP Tool hoặc chữ ký hàm public giữa các crate khi chưa được duyệt.
- **Unit Test bắt buộc:**
  - `image-engine`: Test Downscale-Before-Blur, trích xuất OKLCH, và xác nhận `blake3` cache hit trả về đúng file mà không re-encode.
  - `css-compiler`: Test xác nhận output CSS **không chứa** `backdrop-filter`, **không chứa** `data:image/`, và **có chứa** quy tắc bảo vệ `pre`/`code`.
- **Checklist bắt buộc trước khi báo cáo hoàn thành:**
  1. `cargo fmt --all -- --check` (Pass)
  2. `cargo clippy --workspace --all-targets -- -D warnings` (Pass)
  3. `cargo test --workspace` (Pass 100%)