# PROJECT_SPEC.md — AgentTheme Studio (Ultra-Lightweight Edition)

Tài liệu đặc tả kỹ thuật chuẩn (Single Source of Truth) dành cho Orchestrator và các Sub-Agent thực hiện dự án **AgentTheme Studio**. Mọi thiết kế, mã nguồn và kiểm thử phải bám sát 100% tài liệu này.

---

## 1. Tổng quan & Mục tiêu sản phẩm

**AgentTheme Studio** là công cụ tạo và áp dụng theme động siêu nhẹ cho ứng dụng **Google Antigravity (AGY)** trên Windows. Công cụ được cài trực tiếp vào môi trường của Agent thông qua **Local MCP Server** (`stdio`).

### Mục tiêu cốt lõi
1. **Prompt-Driven:** Người dùng gõ lệnh trực tiếp trong khung chat của Agent (kèm đường dẫn ảnh hoặc yêu cầu mở bảng cài đặt) để tạo/đổi theme tức thì.
2. **Zero-Touch System:** Không giải nén, không sửa đổi `app.asar` hay bất kỳ file nào trong thư mục cài đặt của app đích. Không bị reset khi khởi động lại hoặc khi app tự cập nhật.
3. **Ultra-Lightweight:** 1 file thực thi duy nhất (`< 3MB`), RAM `< 5MB`, khởi động `< 5ms`, **0% CPU/RAM chạy ngầm**.
4. **Protected Zones:** Tách biệt hoàn toàn vùng đọc (khung Chat) và vùng lập trình (Code Block, Syntax Highlighting, Code Diff) khỏi ảnh nền và màu trích xuất.

---

## 2. Ràng buộc kỹ thuật bắt buộc (Hard Constraints)

- **CẤM can thiệp `app.asar`:** Chỉ tiêm CSS/JS vào RAM thông qua **Chromium DevTools Protocol (CDP)**.
- **CẤM Async Runtime nặng:** Không dùng `tokio`, `async-std`, `reqwest`, `hyper`. Toàn bộ I/O (`stdio`, `TcpStream`, WebSocket) dùng **Blocking / Sync I/O thuần**.
- **CẤM `backdrop-filter: blur()` thời gian thực:** Mọi hiệu ứng làm mờ và lớp phủ ánh sáng phải được **tiền xử lý (pre-bake)** bằng Rust thành file ảnh tĩnh.
- **CẤM bơm ảnh Base64 qua CDP:** Không nhúng `data:image/...;base64,...` vào `<style>`. Trỏ trực tiếp tới file ảnh tĩnh đã cache tại `~/.agent-theme/cache/`.
- **Stdio Hygiene:** Tuyệt đối không dùng `println!()` / `print!()` trong toàn bộ workspace để bảo vệ luồng JSON-RPC `stdout` của MCP. Mọi log phải ghi ra `stderr`.
- **Error Handling:** Cấm `.unwrap()` / `.expect()` trong production code (chỉ dùng trong `#[cfg(test)]`). Dùng `thiserror` (lib) và `anyhow` (bin).

---

## 3. Tech Stack & Cấu trúc Cargo Workspace

### 3.1. Cấu hình `Cargo.toml` gốc
```toml
[workspace]
resolver = "2"
members = [
    "crates/image-engine",
    "crates/css-compiler",
    "crates/cdp-bridge",
    "crates/agent-theme-cli",
]

[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

### 3.2. Danh sách thư viện chuẩn (Sync & Lightweight)
- **Xử lý ảnh:** `image` (default-features = false, chỉ bật png/jpeg/webp), `fast_image_resize` (SIMD), `fastblur` (StackBlur O(1)), `zune-jpeg` (encode preview nhanh).
- **Màu sắc & Cache:** `blake3` (hash cache 0ms), thuật toán gom cụm màu K-Means/Median Cut trong không gian **OKLCH**.
- **Giao tiếp & CLI:** `tungstenite` (Sync WebSocket), `serde` + `serde_json` (JSON-RPC & Config), `thiserror`, `anyhow`.
- **UI Settings Drawer:** HTML / CSS / Vanilla JS thuần, nhúng tĩnh vào binary qua `include_str!`.

### 3.3. Cấu trúc thư mục
```text
agent-theme-studio/
├── Cargo.toml
├── PROJECT_SPEC.md
├── AGENT_RULES.md
├── assets/
│   └── drawer.js             # Shadow DOM Settings Drawer (HTML+CSS+JS thuần)
└── crates/
    ├── image-engine/         # Downscale-Before-Blur, OKLCH, Blake3 Cache
    ├── css-compiler/         # Biên dịch CSS 3 lớp + Protected Zones + WCAG
    ├── cdp-bridge/           # Sync WebSocket, Auto-Discovery 9222..=9230, Shim
    └── agent-theme-cli/      # Multi-call Binary (--mcp và --shim)
```

---

## 4. Đặc tả chi tiết các Module

### 4.1. `crates/image-engine` (Xử lý ảnh `< 30ms` & Cache `0ms`)
- **Input:** `image_path: PathBuf`, `mode: LightingMode (Dark | Frosted | Light)`, `blur_radius: u32`, `is_preview: bool`.
- **Pipeline:**
  1. Tính khóa băm: `key = blake3(raw_bytes + mode + blur_radius + is_preview)`.
  2. Kiểm tra `~/.agent-theme/cache/<key>.<jpg|webp>`. Nếu tồn tại → trả về kết quả ngay lập tức (`0ms`).
  3. **Downscale-Before-Blur:** Dùng `fast_image_resize` thu nhỏ ảnh về ~1/4 kích thước (tối đa `960x540`).
  4. Trích xuất bảng màu chủ đạo trong không gian **OKLCH** (1 màu `accent`, 1 màu `surface_tint`).
  5. Chạy **StackBlur** (`fastblur`) với bán kính tỉ lệ theo ảnh đã thu nhỏ.
  6. Phủ lớp scrim theo chế độ:
     - `Dark`: Phủ đen 65–80%, giảm bão hòa nhẹ.
     - `Frosted`: Phủ trung tính 45–55%, giữ màu nghệ thuật.
     - `Light`: Phủ trắng 75–85%, đảo tone chữ sang tối.
  7. Encode ra `zune-jpeg` (nếu `is_preview == true`) hoặc `.webp` (nếu lưu preset) vào thư mục cache.
- **Output:** `ProcessedThemeAsset { cached_image_path, accent_hex, surface_tint_rgba, text_primary, text_muted }`.

### 4.2. `crates/css-compiler` (Kiến trúc CSS 3 Lớp)
Biên dịch `ProcessedThemeAsset` + `ProtectedZoneConfig` thành chuỗi CSS tự chứa:
1. **Lớp 0 (Global Canvas):** Gán ảnh nền từ `cached_image_path` (dạng `file:///...`) vào `body` / `#root` với `background-size: cover; background-attachment: fixed;`.
2. **Lớp 1 (Chrome / Sidebar):** Nền bán trong suốt `rgba(..., 0.55..0.75)` dùng `surface_tint_rgba`.
3. **Lớp 2 (Protected Zones — Khóa cứng):**
   - Khung Chat dùng biến `--ats-chat-opacity` (mặc định `0.92`).
   - Code Block & Diff bắt buộc áp dụng bộ chọn loại trừ:
     ```css
     :not(pre):not(code):not([class*="hljs"]):not([class*="shiki"]):not([class*="cm-"])
     ```
   - Không ghi đè màu syntax highlight hoặc màu diff (added/removed).
   - Tự động kiểm tra và đảm bảo độ tương phản chữ đạt tối thiểu **WCAG AA (>= 4.5:1)**.

### 4.3. `crates/cdp-bridge` (Zero-Touch Injection)
- **Auto-Discovery:** Quét nhanh các cổng cục bộ `9222..=9230` (HTTP GET `/json` qua `TcpStream` với timeout ngắn `50ms`) để tìm danh sách WebSocket URL của các cửa sổ Electron đang mở.
- **Idempotent Injection:**
  - Bơm CSS vào thẻ `<style id="ats-injected-theme">` (cập nhật đè nếu đã tồn tại).
  - Bơm Shadow DOM Drawer gắn vào `<agent-theme-studio-root>` với `attachShadow({ mode: 'open' })`.
- **Chế độ `--shim <app_path>`:**
  1. Spawn tiến trình `<app_path>` kèm cờ `--remote-debugging-port=9222` (hoặc cổng trống đầu tiên trong dải `9222..=9230`).
  2. Chờ cổng mở (tối đa 5 giây, poll mỗi 50ms).
  3. Đọc cấu hình đang lưu tại `~/.agent-theme/active.json` và bơm CSS qua CDP.
  4. **Thoát ngay lập tức (`std::process::exit(0)`)**.

### 4.4. `crates/agent-theme-cli` (Multi-call Binary & MCP Server)
- **Phân nhánh CLI:**
  - `agent-theme.exe --shim <app_path>` → Chạy Shim Launcher.
  - `agent-theme.exe --mcp` → Chạy MCP Server qua `stdio` (JSON-RPC 2.0).
- **4 MCP Tools bắt buộc:**

```json
[
  {
    "name": "open_theme_panel",
    "description": "Mở bảng cài đặt theme nổi (Shadow DOM Drawer) ngay trong cửa sổ app.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "tab": { "type": "string", "enum": ["image", "lighting", "code"] }
      }
    }
  },
  {
    "name": "apply_image_theme",
    "description": "Tạo và áp dụng theme từ đường dẫn ảnh đầu vào.",
    "inputSchema": {
      "type": "object",
      "required": ["image_path"],
      "properties": {
        "image_path": { "type": "string" },
        "mode": { "type": "string", "enum": ["dark", "frosted", "light"], "default": "dark" },
        "blur_radius": { "type": "integer", "minimum": 0, "maximum": 100, "default": 24 }
      }
    }
  },
  {
    "name": "update_protected_zones",
    "description": "Chỉnh riêng độ đục khung chat và bảng màu cho Code Block.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "chat_opacity": { "type": "number", "minimum": 0.5, "maximum": 1.0 },
        "code_theme": { "type": "string", "enum": ["native", "one-dark", "catppuccin", "github-light"] }
      }
    }
  },
  {
    "name": "reset_theme",
    "description": "Gỡ bỏ toàn bộ theme đã bơm và khôi phục giao diện mặc định.",
    "inputSchema": { "type": "object", "properties": {} }
  }
]
```

---

## 5. Đặc tả Shadow DOM Settings Drawer (`assets/drawer.js`)

- Trượt từ cạnh phải cửa sổ Electron, chiều rộng `320px`, cô lập hoàn toàn trong `ShadowRoot`.
- Gồm 3 tab tương ứng với `open_theme_panel`:
  1. **Image:** Nhập đường dẫn / chọn file ảnh, hiển thị bảng màu OKLCH vừa trích xuất.
  2. **Lighting:** Chọn nhanh 3 nút `Dark` / `Frosted` / `Light`, thanh trượt `Blur Radius (0–100)`.
  3. **Protected Zones:** Thanh trượt `Chat Opacity (50%–100%)`, dropdown chọn `Code Block Theme`, nút `Reset Default`.

---

## 6. Lộ trình thực hiện & Tiêu chí nghiệm thu (Definition of Done)

### Phase 0: Blueprint & Workspace Setup
- Khởi tạo Cargo Workspace, `Cargo.toml` gốc, lưu `PROJECT_SPEC.md` và `AGENT_RULES.md`.
- Xác nhận `cargo check --workspace` thành công, không kéo `tokio` trong `Cargo.lock`.

### Phase 1: Core Engine (`image-engine` + `css-compiler`)
- Hoàn thiện pipeline Downscale-Before-Blur, trích xuất OKLCH, cache `blake3` và biên dịch CSS 3 lớp.
- **Test bắt buộc:**
  - `image-engine`: Cache hit trả về đường dẫn hợp lệ; xử lý ảnh mẫu hoàn thành `< 30ms` ở bản release.
  - `css-compiler`: Output CSS **không chứa** `backdrop-filter`, **không chứa** `data:image/`, và **có chứa** quy tắc bảo vệ `pre`/`code`.

### Phase 2: CDP Bridge & Shim (`cdp-bridge` + `--shim`)
- Hoàn thiện Sync WebSocket, Auto-Discovery `9222..=9230`, bơm CSS idempotent và chế độ `--shim`.
- **Test bắt buộc:** Kiểm thử thực tế trên 1 app Electron bất kỳ, xác nhận theme tự áp lại khi tắt/mở qua `--shim` và tiến trình shim tự thoát.

### Phase 3: MCP Server & Shadow DOM Drawer (`--mcp` + `assets/drawer.js`)
- Hoàn thiện giao thức JSON-RPC 2.0 cho 4 MCP Tools và nhúng `drawer.js` qua `include_str!`.
- **Checklist nghiệm thu cuối cùng:**
  1. `cargo fmt --all -- --check` → **PASS**
  2. `cargo clippy --workspace --all-targets -- -D warnings` → **PASS**
  3. `cargo test --workspace` → **PASS 100%**
  4. `cargo build --release` → File `agent-theme.exe` dung lượng `< 3MB`.