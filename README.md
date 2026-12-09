# Better Roco PVP · 洛克王国：世界视觉战术助手

基于 **Tauri v2 + Rust + ONNX Runtime (`ort`) + SQLite (`rusqlite`) + React/TypeScript** 构建的《洛克王国：世界》纯只读视觉识别 PVP 实时战术悬浮助手。

> **合规声明**：本工具仅通过只读 Windows 屏幕捕获（`EnumWindows` / `BitBlt`）与本地离线 PP-OCRv4 ONNX 模型识别游戏画面，**不读取游戏内存、不注入游戏进程、不抓包、不模拟任何键鼠自动操作**。

---

## 核心特性（v0.4 · S5 全量图鉴 + 多场景状态机 + 自动播报记牌）

- **S5 全量 SQLite 数据底座（[roco_world.db](data/roco_world.db)）**：
  - 整合 BWIKI S5「圣龙宝藏」图鉴与 MIT 开源社区数据（详见 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)），内置 **706 精灵条目（覆盖 S5 674 形态）、637 个技能（含 608 个 S5 最新技能校准）、22,910 条可学技能映射、169 条特性说明、13 种印记规则**。
- **BetterGI 式多场景状态机 & 自动记牌**：
  - 自动区分 **非战斗/大厅（自动隐藏 HUD）**、**选首发阶段（自动读取我方 6 宠，随机队零手配）**、**出招动画/播报期** 与 **战斗选招回合**。
  - 自动抓取顶部动作播报条（`使出了 ★X 技能` / `召唤了 精灵`），整局累计对手已暴露技能与场下精灵，实时更新配招推测。
- **我的 6 宠队伍配置 & 场下联防换宠建议**：
  - 支持配置出战 6 宠、性格与 3×10 天分（保存至 `data/user_team.json`），对位劣势时自动推荐抗性/反打最优换宠目标。
- **零 OpenCV 依赖的纯 Rust 视觉管线**：
  - `FrameStabilityGate` 帧变化门控 + `ort` 本地运行 `ch_PP-OCRv4_det_infer.onnx` / `ch_PP-OCRv4_rec_infer.onnx`。

---

## 目录结构

```text
├── config/                  # 16:9 UI 区域（ROI）与倾斜角度配置
├── data/                    # 18属性克制表、roco_world.db（全量SQLite）、补充JSON与本地ONNX模型
├── samples/                 # 实机测试截图
├── scripts/                 # build_db.py（重建SQLite）、setup_models.ps1（提取ONNX模型）
├── src/                     # React + TypeScript 控制台（战术总览/6宠配置/全量图鉴）与透明 HUD
├── src-tauri/               # Rust 后端：Win32 采图、ONNX OCR、SQLite 知识库、联防决策与 Tauri 命令
├── THIRD_PARTY_LICENSES.md  # 开源数据归属与 MIT 声明
└── legacy-python/           # 早期 Python 视觉原型归档
```

---

## 本地开发与构建

### 1. 准备本地 ONNX 模型
将 PP-OCRv4 模型放到 `data/models/`（含 `ch_PP-OCRv4_det_infer.onnx`、`ch_PP-OCRv4_rec_infer.onnx`、`ppocr_keys.txt`、`onnxruntime.dll`），已有 Python `.venv` 时可运行：
```powershell
powershell -ExecutionPolicy Bypass -File scripts/setup_models.ps1
```

### 2. 运行与测试
```powershell
npm install

# 启动 Tauri 桌面端开发模式
npm run tauri dev

# 运行 Rust 单元测试 + 端到端视觉识别测试
cargo test --manifest-path src-tauri/Cargo.toml

# 构建生产可执行程序
npm run tauri build
```
