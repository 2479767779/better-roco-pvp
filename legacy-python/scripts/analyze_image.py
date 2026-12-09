"""CLI script to run vision OCR + tactical analysis on a single PVP screenshot."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from roco_pvp.advisor import TacticalAdvisor
from roco_pvp.knowledge import KnowledgeBase
from roco_pvp.vision.capture import load_image, save_image
from roco_pvp.vision.parser import BattleScreenParser


def main() -> int:
    parser = argparse.ArgumentParser(description="Analyze a 《洛克王国：世界》 PVP screenshot.")
    parser.add_argument("image", help="Path to the 16:9 PVP screenshot")
    parser.add_argument("--debug-out", help="Optional path to save ROI debug overlay image")
    parser.add_argument("--json-out", help="Optional path to save full BattleState + BattleAdvice JSON")
    parser.add_argument("--enemy-skill", action="append", default=[], help="Observed enemy skill name (repeatable)")
    args = parser.parse_args()

    kb = KnowledgeBase()
    screen_parser = BattleScreenParser(kb)
    advisor = TacticalAdvisor(kb)

    img = load_image(args.image)
    state = screen_parser.parse(img)
    if args.enemy_skill:
        state.enemy_observed_skills = list(args.enemy_skill)

    advice = advisor.analyze(state)

    if args.debug_out:
        dbg = screen_parser.draw_debug_overlay(img, state)
        save_image(args.debug_out, dbg)
        print(f"[Debug ROI image saved]: {args.debug_out}")

    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        payload = {"state": state.to_dict(), "advice": advice.to_dict()}
        out_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        print(f"[JSON output saved]: {out_path}")

    print("=== 战局识别结果 ===")
    print(
        f"我方: {state.self_unit.name} (raw={state.self_unit.raw_name!r}) Lv.{state.self_unit.level} "
        f"HP {state.self_unit.hp_current}/{state.self_unit.hp_max} 能量 {state.self_unit.energy}/{state.self_unit.energy_max}"
    )
    print(
        f"敌方: {state.enemy_unit.name} (raw={state.enemy_unit.raw_name!r}) Lv.{state.enemy_unit.level} "
        f"HP {state.enemy_unit.hp_percent}% 能量 {state.enemy_unit.energy}"
    )
    print("我方技能栏:")
    for sk in state.self_skills:
        print(
            f"  [{sk.slot}] {sk.name} (raw={sk.raw_name!r}) | 耗能={sk.cost} | 面板威力={sk.live_power} (raw_pwr={sk.raw_power!r})"
        )

    print("\n=== 战术分析建议 ===")
    print(f"属性: 我方={'/'.join(advice.self_types)} vs 敌方={'/'.join(advice.enemy_types)}")
    print(f"速度线: {advice.speed_comparison}")
    for note in advice.matchup_notes:
        print(f"  - {note}")
    print(f"核心结论: {advice.summary}")
    print("动作评分排序:")
    for idx, ev in enumerate(advice.skill_evaluations, 1):
        mult_str = f" {ev.type_mult:g}x" if ev.type_mult is not None else ""
        print(f"  {idx}. [{ev.slot}] {ev.name} (耗能{ev.cost}, 评分{ev.score}{mult_str}) -> {ev.reason}")

    if advice.inferred_sets:
        print("敌方主流配招推测:")
        for s in advice.inferred_sets:
            print(f"  - {s.set_name} ({s.probability*100:.0f}%): 未暴露 {', '.join(s.unrevealed_skills)} | {s.threat_note}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
