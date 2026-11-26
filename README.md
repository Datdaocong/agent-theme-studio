# AgentTheme Studio — Ultra-Lightweight 4K Theme Engine for Google Antigravity

![AgentTheme Studio Hero Preview](./docs/images/hero-preview.png)

**AgentTheme Studio** là công cụ tạo và áp dụng hình nền 4K & bảng màu giao diện động siêu nhẹ dành riêng cho **Google Antigravity (AGY)** trên Windows. Toàn bộ hệ thống được đóng gói trong **1 file thực thi Rust duy nhất (`agent-theme.exe`)**, can thiệp giao diện hoàn toàn trong RAM qua **Chromium DevTools Protocol (CDP)** mà không chạm vào bất kỳ file gốc nào của ứng dụng.

| Thông số kỹ thuật | Giá trị thực tế (Release Build) |
| :--- | :--- |
| **Dung lượng Binary** | **`~1.73 MB`** (1 file `.exe` độc lập, Sync I/O thuần, không `tokio`) |
| **Tiêu thụ RAM / CPU chạy nền** | **`0 MB / 0%`** (Zero-Idle Daemon — bơm xong thoát ngay) |
| **Độ phân giải ảnh nền** | **Adaptive 4K (`3840x2160`)** khi sắc nét (`blur <= 4`) • **`1280x720`** khi làm mờ (`blur > 4`) |
| **Hiệu ứng làm mờ thời gian thực** | **`0 Live Blur`** (Cấm tuyệt đối `backdrop-filter: blur()`, tiền xử lý O(1) `StackBlur` bằng SIMD) |
| **Tốc độ nạp ảnh 4K vào GPU** | **`< 5 ms`** qua Ephemeral Local HTTP Streaming (`127.0.0.1:0`) • **`0 ms` Cache Hit (`blake3`)** |
| **An toàn hệ thống** | **100% Zero-Touch `app.asar`** (Không giải nén, không chỉnh sửa file cài đặt, sống sót qua mọi bản cập nhật) |

---

## Tính năng nổi bật

### 1. Adaptive Resolution & Zero-Lag 4K Injection
- **Chế độ sắc nét (`blur_radius <= 4`):** Giữ nguyên độ phân giải gốc lên tới **4K (`3840x2160`)**, phủ lớp scrim ánh sáng bằng SIMD và lưu `.webp` chất lượng cao tại `~/.agent-theme/cache/<blake3>.webp`.
- **Chế độ làm mờ nghệ thuật (`blur_radius > 4`):** Tự động áp dụng **Downscale-Before-Blur (`1280x720`)** trước khi chạy thuật toán O(1) `StackBlur`, mang lại dải chuyển màu (gradient) mịn màng, không bị hiện tượng vệt màu (banding) và giữ 60fps tuyệt đối khi cuộn trang.
- **Ephemeral HTTP Streaming (`127.0.0.1:0`):** Truyền thẳng luồng nhị phân `.webp` 4K vào `Blob` -> `URL.createObjectURL` của trình duyệt trong vài mili-giây mà không nhồi chuỗi Base64 lớn vào V8 heap.

---

### 2. Kiến trúc CSS 3 Lớp & Vùng Bảo Vệ Tuyệt Đối (Protected Zones)

![Protected Zones & Code Block Isolation](./docs/images/code-protection.png)

- **Lớp 0 — Global 4K Canvas:** Phủ ảnh nền toàn khung hình với `background-size: cover; background-attachment: fixed`.
- **Lớp 1 — Navigation & Accent Composer:** Thanh điều hướng pha màu `surface_tint` trích xuất tự động từ ảnh trong không gian màu cảm nhận **OKLCH**; khung nhập prompt nổi bật với viền `1px solid var(--ats-accent)`.
- **Lớp 2 — Protected Zones (Khung Chat & Code Block):**
  - Điều chỉnh độc lập độ đục khung tin nhắn (`--ats-chat-opacity`) và khung mã nguồn (`--ats-code-opacity`).
  - Khóa cứng và cách ly hoàn toàn các thẻ `<pre>`, `<code>`, token syntax highlighting (`shiki`, `hljs`, `cm-`) và màu Code Diff (xanh thêm / đỏ xóa).
  - Tự động hiệu chỉnh độ tương phản chữ đạt chuẩn tối thiểu **WCAG AA ($\ge 4.5:1$)**.

---

### 3. Bảng Cài Đặt Nổi Shadow DOM (`Ctrl + Shift + T`)

![Shadow DOM Floating Settings Drawer](./docs/images/settings-drawer.png)

- Cô lập tuyệt đối bên trong `<agent-theme-studio-root>` (`attachShadow({ mode: 'open' })`), không xung đột CSS với React/Tailwind của Antigravity.
- **Kéo thả 60fps & Resize đa hướng:** Kéo thanh tiêu đề bằng Pointer Events + `translate3d(x, y, 0)`, tự động kẹp tọa độ trong vùng nhìn thấy, kéo giãn 5 cạnh/góc (`260px–540px`) và tự lưu vị trí vào `localStorage`.
- **3 Tab trực quan:**
  1. **Image:** Kéo-thả hoặc chọn file ảnh trực tiếp, xem trước thumbnail, mã màu OKLCH (`Accent` & `Surface Tint`) và **5 Preset 1-Click** (`Sharp Dark`, `Cinematic Dim`, `Soft Frosted`, `Clean Light`, `High-Contrast Code`).
  2. **Lighting:** Chuyển nhanh 3 chế độ ánh sáng (`Dark` / `Frosted` / `Light`) và thanh trượt `Blur Radius (0–60px)`.
  3. **Protected:** Thanh trượt `Chat Opacity (40–100%)`, `Code Block Opacity (30–100%)` phản hồi tức thì ở `0ms` trên DOM, chọn bảng màu `Syntax Theme` (`Native`, `One Dark`, `Catppuccin`, `GitHub Light`) và nút `Reset Default`.

---

### 4. Silent Skill Integration ("Gọi Tool Câm")
- Tích hợp sẵn skill `agent-theme-studio` theo cơ chế **Zero-Reasoning & Silent Output**: khi bạn yêu cầu đổi ảnh nền hay chỉnh giao diện trong khung chat, Agent gọi thẳng MCP tool ngay ở lượt đầu tiên (không quét file workspace, không suy nghĩ dài dòng) và chỉ phản hồi đúng 1 ký tự `✓`.

---

## Hướng dẫn Cài đặt (Windows)

### Cách 1: Cài đặt tự động bằng 1 lệnh PowerShell (Khuyên dùng)

Mở **PowerShell** và chạy lệnh:

```powershell
irm https://raw.githubusercontent.com/Datdaocong/agent-theme-studio/main/scripts/install.ps1 | iex
```

**Script cài đặt sẽ tự động thực hiện:**
1. Tải gói phát hành `agent-theme-windows-x64.zip` mới nhất từ GitHub Releases.
2. Giải nén `agent-theme.exe` vào `%LOCALAPPDATA%\AgentTheme` và thêm vào biến môi trường `PATH` của User.
3. Chạy `agent-theme.exe --install` để:
   - Sao chép binary chuẩn vào `%USERPROFILE%\.agent-theme\bin\agent-theme.exe`.
   - Đăng ký MCP Server `agent-theme-studio` vào `%USERPROFILE%\.gemini\config\mcp_config.json`.
   - Đồng bộ `SKILL.md` vào `%USERPROFILE%\.gemini\antigravity\skills\agent-theme-studio\SKILL.md`.
   - Gắn cờ `--remote-debugging-port=9222` vào các shortcut **Antigravity** trên Desktop, Start Menu và Taskbar Pinned (giữ nguyên đường dẫn `Antigravity.exe` gốc).

---

### Cách 2: Tải thủ công hoặc Build từ mã nguồn Rust

**Tải từ GitHub Releases:**
1. Tải `agent-theme-windows-x64.zip` tại trang [Releases](https://github.com/Datdaocong/agent-theme-studio/releases).
2. Giải nén và chạy:
   ```powershell
   .\agent-theme.exe --install
   ```

**Hoặc tự biên dịch từ mã nguồn (Yêu cầu Rust `1.80+`):**
```powershell
git clone https://github.com/Datdaocong/agent-theme-studio.git
cd agent-theme-studio
cargo build --release
.\target\release\agent-theme.exe --install
```

---

## Hướng dẫn Sử dụng

### 1. Khởi động Antigravity lần đầu sau khi cài
> **Lưu ý quan trọng:** Nếu Antigravity đang mở sẵn trước khi cài, hãy đóng cửa sổ và thoát hẳn tiến trình ngầm ở **System Tray** (hoặc khi bạn gọi lệnh đổi theme lần đầu trong chat, `agent-theme` sẽ tự động kích hoạt **Graceful Relaunch** để khởi động lại Antigravity kèm cổng CDP `9222` và bơm theme ngay lập tức).

### 2. Thao tác với Bảng Cài Đặt Nổi (Floating Settings Drawer)

| Phím tắt / Thao tác | Chức năng |
| :--- | :--- |
| **`Ctrl + Shift + T`** | Bật / tắt bảng cài đặt nổi **AgentTheme Studio** ngay trong cửa sổ Antigravity |
| **Kéo thanh tiêu đề (Header)** | Di chuyển tự do bảng cài đặt ở tốc độ 60fps |
| **Double-click thanh tiêu đề** | Đặt lại vị trí và kích thước mặc định (`300x460`, góc trên bên phải) |
| **Kéo cạnh trái / phải / dưới / góc** | Thay đổi kích thước bảng (`260px–540px` rộng, tối đa `85vh` cao) |
| **`Esc` hoặc Click ra ngoài** | Đóng nhanh bảng cài đặt |

### 3. Các câu Prompt mẫu điều khiển trực tiếp trong khung Chat

Bạn có thể gõ tự nhiên bằng tiếng Việt hoặc tiếng Anh trong khung chat của Antigravity:

| Mục đích | Câu Prompt mẫu |
| :--- | :--- |
| **Áp ảnh nền 4K sắc nét (`Sharp Dark`)** | `Apply theme image="C:\Wallpapers\cyberpunk-4k.jpg" preset=sharp-dark mode=dark blur=0` |
| **Áp ảnh nền kính mờ (`Soft Frosted`)** | `Đổi hình nền sang "D:\Pictures\aurora.png" chế độ frosted, độ mờ 22` |
| **Áp giao diện sáng (`Clean Light`)** | `Apply theme image="C:\Wallpapers\minimal.jpg" preset=clean-light` |
| **Mở bảng cài đặt nổi qua Chat** | `Mở bảng cài đặt theme ở tab lighting` |
| **Tinh chỉnh độ đục Chat & Code Block** | `Chỉnh chat opacity 0.60, code opacity 0.75, code theme catppuccin` |
| **Khôi phục giao diện gốc tức thì** | `Reset theme về mặc định` |

---

## Xử lý sự cố (Troubleshooting) & Gỡ cài đặt

### Sự cố thường gặp
1. **Bấm `Ctrl + Shift + T` chưa hiện bảng cài đặt:**
   - Nguyên nhân: Cửa sổ Antigravity hiện tại được mở trước khi gắn cờ `--remote-debugging-port=9222`.
   - Khắc phục: Gõ bất kỳ lệnh đổi theme/mở bảng theme nào vào khung chat (MCP sẽ tự động Graceful Relaunch Antigravity trên cổng `9222`), hoặc đóng hoàn toàn Antigravity rồi mở lại từ biểu tượng trên Desktop / Taskbar.
2. **Ảnh nền hiển thị chưa đủ nét:**
   - Hãy chọn preset **`Sharp Dark`** hoặc đặt `blur_radius` về `0` (hoặc `<= 4`). Khi `blur_radius <= 4`, `image-engine` giữ nguyên độ phân giải gốc lên tới **4K (`3840x2160`)**.

### Gỡ cài đặt hoàn toàn (`--uninstall`)
Để gỡ bỏ cấu hình MCP, xóa skill, khôi phục toàn bộ shortcut Antigravity về nguyên trạng và gỡ lớp CSS giao diện ngay lập tức mà không cần khởi động lại ứng dụng:

```powershell
agent-theme.exe --uninstall
```

---

## Kiến trúc Cargo Workspace

```text
agent-theme-studio/
├── Cargo.toml                        # Cấu hình LTO fat, opt-level = "z", strip = true
├── agy-theme.bat                     # Script cài đặt nhanh 1-click trên Windows
├── assets/
│   ├── drawer.js                     # Shadow DOM Floating Drawer (Vanilla JS, 60fps Drag & Resize)
│   └── sample-wallpaper.jpg          # Ảnh nền mẫu đi kèm
├── crates/
│   ├── image-engine/                 # Adaptive 4K Sharp / 720p StackBlur, OKLCH K-Means, Blake3 Cache
│   ├── css-compiler/                 # Biên dịch CSS 3 lớp, Protected Zones & kiểm tra tương phản WCAG AA
│   ├── cdp-bridge/                   # Sync WebSocket CDP, Parallel Broadcast, Ephemeral HTTP 4K Streamer
│   └── agent-theme-cli/              # Multi-call Binary (--mcp, --install, --uninstall, --relaunch, --shim)
├── docs/images/                      # Ảnh chụp màn hình thực tế trên Google Antigravity
├── scripts/install.ps1               # Trình cài đặt tự động 1-liner qua PowerShell
└── skills/agent-theme-studio/        # Skill Silent Mode dành cho Agent
```

## Giấy phép (License)
Phát hành dưới giấy phép **MIT License**.
