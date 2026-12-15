# Better Roco PVP · 强化学习自博弈训练 (`rl/`)

基于纯 Rust 模拟器 `roco-sim`（C-ABI 向量化动态库 `roco_sim.dll` / `libroco_sim.so`）构建的高速 6v6 PVP 自博弈训练管线。

## 快速开始

```powershell
# 1. 编译 Rust 模拟器动态库
$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\msys64\mingw64\bin;$env:PATH"
cargo build --manifest-path roco-sim/Cargo.toml --release

# 2. 验证向量化并行环境吞吐
python rl/env.py

# 3. 运行三阶段课程 + 历史快照自博弈 PPO 训练（导出 JSON + ONNX）
python rl/train_ppo.py --envs 32 --updates 120 --rollout-steps 64 --seed 42

# 4. 在 Rust 竞技场中评测神经网络策略与 Neural IS-MCTS
cargo run --manifest-path roco-sim/Cargo.toml --release --bin arena -- --games 50 --mode random --p1 neural_mcts --p2 heuristic

# 5. 生成前端展示数据并打开 AI 自博弈训练可视化看板
python rl/export_dashboard_data.py
npm run dev
# （可选）启动实时训练控制服务，支持在浏览器中直接触发/停止训练并实时刷新曲线
python rl/dashboard_server.py
```

## 模型产物

- `data/models/pvp_policy_value.json`：供 `roco-sim` 纯 Rust `PolicyValueNet` 零依赖加载。
- `data/models/pvp_policy_value.onnx`：标准 ONNX Opset 17 模型（输入 `obs[batch, 98]`，输出 `policy_logits[batch, 13]` 与 `value[batch, 1]`）。
