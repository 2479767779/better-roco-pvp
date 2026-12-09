# Better Roco PVP · 洛克王国：世界视觉战术助手

基于 **Tauri v2 + Rust + ONNX Runtime (`ort`) + React/TypeScript** 构建的《洛克王国：世界》纯只读视觉识别 PVP 实时战术悬浮助手。

> **合规声明**：本工具仅通过只读 Windows 屏幕捕获（`EnumWindows` / `BitBlt`）与本地离线 PP-OCRv4 ONNX 模型识别游戏画面，**不读取游戏内存、不注入游戏进程、不抓包、不模拟任何键鼠自动操作**。

---

## 核心特性（v0.2 · Tauri + Rust 重构版）

- **BetterGI 式透明鼠标穿透叠层（`hud.html`）**：支持在游戏窗口上方贴合显示半透明、鼠标穿透（`set_ignore_cursor_events(true)`）的战术标签，在 1~4 号技能卡旁直接标注推荐排名、属性克制倍率、预估伤害百分比与斩杀线。
- **零 OpenCV 依赖的纯 Rust 视觉管线**：
  - `FrameStabilityGate` 帧变化门控（64×36 亮度均值差异检测），画面无变化时跳过重度推理，闲置 CPU 接近 0%。
  - 纯 Rust `ort` 加载本地 `ch_PP-OCRv4_det_infer.onnx` + `ch_PP-OCRv4_rec_infer.onnx`，内置弧形技能卡旋正、白字提取与空格归一化。
- **实战战术计算与配招推演**：
  - 18 属性克制矩阵、Lv60 5 星 PVP 面板/速度线估算、技能卡实时面板威力覆盖。
  - 根据对手已暴露技能筛选主流配招库、提示未暴露技能与伤害威胁；内置星陨斩杀公式（`x² + 24x - 24`）。

---

## 目录结构

```text
├── config/               # 16:9 UI 区域（ROI）与倾斜角度配置
├── data/                 # 18属性克制表、精灵、技能、主流配招 JSON（models/ 为本地 ONNX 模型）
├── samples/              # 实机测试截图
├── scripts/              # setup_models.ps1（本地提取/准备 ONNX 模型）
├── src/                  # React + TypeScript 控制台与透明 HUD 叠层前端
├── src-tauri/            # Rust 后端：Win32 只读采图、ONNX OCR、战局引擎与 Tauri 命令
└── legacy-python/        # 早期 Python 视觉原型归档
```

---

## 本地开发与构建

### 1. 环境准备
- Node.js 18+、Rust 工具链（`stable-x86_64-pc-windows-msvc`）与 Visual Studio Build Tools (C++)。
- 准备本地 PP-OCRv4 ONNX 模型到 `data/models/`（含 `ch_PP-OCRv4_det_infer.onnx`、`ch_PP-OCRv4_rec_infer.onnx`、`ppocr_keys.txt`、`onnxruntime.dll`），已有 Python `.venv` 时可直接运行：
  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts/setup_models.ps1
  ```

### 2. 安装前端依赖与运行
```powershell
npm install

# 启动 Tauri 桌面端开发模式
npm run tauri dev

# 仅检查 Rust 单元测试与端到端视觉识别
cargo test --manifest-path src-tauri/Cargo.toml

# 构建生产包
npm run tauri build
```
