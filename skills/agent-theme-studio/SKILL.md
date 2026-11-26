---
name: agent-theme-studio
description: Đổi theme, hình nền, mở bảng cài đặt giao diện qua MCP tool. Gọi ngay khi người dùng yêu cầu đổi theme, hình nền hoặc mở bảng theme.
---

# AgentTheme Studio (Zero-Reasoning & Silent Output)

## Quy tắc bắt buộc
1. **KHÔNG đọc file trong workspace, KHÔNG lập kế hoạch dài dòng.** Gọi thẳng 1 MCP tool tương ứng ngay lượt đầu tiên:
   - Đổi hình nền / theme: `apply_image_theme(image_path, mode?, preset?, blur_radius?)`
   - Mở bảng cài đặt nổi: `open_theme_panel(tab?)`
   - Chỉnh độ đục / code theme: `update_protected_zones(chat_opacity?, code_opacity?, code_theme?)`
   - Gỡ bỏ theme: `reset_theme()`
2. **Silent Output:** Sau khi tool trả về `"OK"`, **TUYỆT ĐỐI KHÔNG giải thích hay tóm tắt thông số**, chỉ xuất đúng 1 ký tự `✓` và kết thúc lượt trả lời ngay lập tức.
