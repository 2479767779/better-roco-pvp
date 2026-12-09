"""PySide6 translucent always-on-top PVP tactical overlay window."""

from __future__ import annotations

from pathlib import Path
from typing import Optional

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QFont
from PySide6.QtWidgets import (
    QCheckBox,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMainWindow,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from ..advisor import TacticalAdvisor
from ..knowledge import KnowledgeBase
from ..models import BattleAdvice, BattleState
from ..vision.capture import ScreenCapturer, load_image
from ..vision.parser import BattleScreenParser


class TacticalOverlayWindow(QMainWindow):
    """Read-only floating tactical assistant panel."""

    def __init__(self, initial_image: Optional[str] = None) -> None:
        super().__init__()
        self.kb = KnowledgeBase()
        self.parser = BattleScreenParser(self.kb)
        self.advisor = TacticalAdvisor(self.kb)
        self.capturer = ScreenCapturer()

        self._last_image_bgr = None
        self._live_timer = QTimer(self)
        self._live_timer.setInterval(1000)
        self._live_timer.timeout.connect(self.capture_once)

        self._init_ui()
        if initial_image:
            self.analyze_file(initial_image)

    def _init_ui(self) -> None:
        self.setWindowTitle("洛克王国：世界 PVP 战术助手")
        self.resize(420, 680)
        self.setWindowFlag(Qt.WindowStaysOnTopHint, True)
        self.setWindowOpacity(0.94)

        self.setStyleSheet(
            """
            QMainWindow, QWidget#root {
                background-color: #161922;
                color: #e6ebf5;
                font-family: "Microsoft YaHei", "Segoe UI", sans-serif;
            }
            QFrame.card {
                background-color: #1f2430;
                border: 1px solid #2e3648;
                border-radius: 8px;
                padding: 8px;
            }
            QPushButton {
                background-color: #2f6feb;
                color: #ffffff;
                border: none;
                border-radius: 6px;
                padding: 6px 10px;
                font-weight: bold;
            }
            QPushButton:hover { background-color: #3b7ef7; }
            QPushButton#secondary {
                background-color: #2b3242;
                color: #d6deeb;
            }
            QLineEdit {
                background-color: #12151c;
                border: 1px solid #30384a;
                border-radius: 5px;
                padding: 4px 8px;
                color: #e6ebf5;
            }
            QLabel.muted { color: #9aa5b8; font-size: 12px; }
            QLabel.title { color: #7cc4ff; font-weight: bold; font-size: 13px; }
            """
        )

        root = QWidget(objectName="root")
        self.setCentralWidget(root)
        main_layout = QVBoxLayout(root)
        main_layout.setContentsMargins(10, 10, 10, 10)
        main_layout.setSpacing(8)

        # Controls row
        ctrl_row = QHBoxLayout()
        self.btn_load = QPushButton("加载截图")
        self.btn_load.clicked.connect(self._on_pick_file)
        self.btn_live = QPushButton("开始实时识别")
        self.btn_live.setObjectName("secondary")
        self.btn_live.clicked.connect(self._toggle_live)
        self.chk_top = QCheckBox("置顶")
        self.chk_top.setChecked(True)
        self.chk_top.toggled.connect(self._toggle_top)
        ctrl_row.addWidget(self.btn_load)
        ctrl_row.addWidget(self.btn_live)
        ctrl_row.addWidget(self.chk_top)
        main_layout.addLayout(ctrl_row)

        # Manual observed enemy skill input
        obs_row = QHBoxLayout()
        self.txt_observed = QLineEdit()
        self.txt_observed.setPlaceholderText("手动补录敌方已出技能（逗号分隔，如: 音波弹,快速移动）")
        self.btn_recalc = QPushButton("重算")
        self.btn_recalc.setObjectName("secondary")
        self.btn_recalc.clicked.connect(self._reanalyze_last)
        obs_row.addWidget(self.txt_observed)
        obs_row.addWidget(self.btn_recalc)
        main_layout.addLayout(obs_row)

        self.lbl_status = QLabel("就绪：加载截图或点击“开始实时识别”")
        self.lbl_status.setProperty("class", "muted")
        main_layout.addWidget(self.lbl_status)

        # Scrollable content area
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.NoFrame)
        body = QWidget(objectName="root")
        self.body_layout = QVBoxLayout(body)
        self.body_layout.setContentsMargins(0, 0, 0, 0)
        self.body_layout.setSpacing(8)
        scroll.setWidget(body)
        main_layout.addWidget(scroll)

        # Matchup card
        self.card_matchup = self._make_card("对局态势")
        self.lbl_matchup = QLabel("等待画面输入...")
        self.lbl_matchup.setWordWrap(True)
        self.card_matchup.layout().addWidget(self.lbl_matchup)
        self.body_layout.addWidget(self.card_matchup)

        # Summary & Skills card
        self.card_skills = self._make_card("动作推荐排序")
        self.lbl_summary = QLabel("-")
        self.lbl_summary.setWordWrap(True)
        self.lbl_summary.setFont(QFont("Microsoft YaHei", 10, QFont.Bold))
        self.lbl_summary.setStyleSheet("color: #7ee787;")
        self.card_skills.layout().addWidget(self.lbl_summary)
        self.lbl_skills = QLabel("-")
        self.lbl_skills.setWordWrap(True)
        self.card_skills.layout().addWidget(self.lbl_skills)
        self.body_layout.addWidget(self.card_skills)

        # Enemy Intel card
        self.card_intel = self._make_card("敌方配招与威胁推演")
        self.lbl_intel = QLabel("-")
        self.lbl_intel.setWordWrap(True)
        self.card_intel.layout().addWidget(self.lbl_intel)
        self.body_layout.addWidget(self.card_intel)

        self.body_layout.addStretch(1)

    def _make_card(self, title: str) -> QFrame:
        frame = QFrame()
        frame.setProperty("class", "card")
        lay = QVBoxLayout(frame)
        lay.setSpacing(4)
        lbl = QLabel(title)
        lbl.setProperty("class", "title")
        lay.addWidget(lbl)
        return frame

    def _toggle_top(self, checked: bool) -> None:
        self.setWindowFlag(Qt.WindowStaysOnTopHint, checked)
        self.show()

    def _toggle_live(self) -> None:
        if self._live_timer.isActive():
            self._live_timer.stop()
            self.btn_live.setText("开始实时识别")
            self.lbl_status.setText("已停止实时截屏")
        else:
            self.capture_once()
            self._live_timer.start()
            self.btn_live.setText("停止实时识别")

    def _on_pick_file(self) -> None:
        file_path, _ = QFileDialog.getOpenFileName(
            self, "选择 PVP 截图", str(Path.cwd()), "Images (*.png *.jpg *.jpeg *.bmp)"
        )
        if file_path:
            self.analyze_file(file_path)

    def analyze_file(self, path: str) -> None:
        bgr = load_image(path)
        self._last_image_bgr = bgr
        self._run_pipeline(bgr, f"已加载文件: {Path(path).name}")

    def capture_once(self) -> None:
        bgr, src = self.capturer.grab_bgr()
        self._last_image_bgr = bgr
        self._run_pipeline(bgr, f"实时捕获: {src}")

    def _reanalyze_last(self) -> None:
        if self._last_image_bgr is not None:
            self._run_pipeline(self._last_image_bgr, "已按补录技能重新计算")

    def _run_pipeline(self, bgr, source_label: str) -> None:
        state = self.parser.parse(bgr)
        raw_obs = self.txt_observed.text().strip()
        if raw_obs:
            parts = [p.strip() for p in raw_obs.replace("，", ",").split(",") if p.strip()]
            state.enemy_observed_skills = [self.kb.match_skill(p) or p for p in parts]
        advice = self.advisor.analyze(state)
        self.render_advice(state, advice, source_label)

    def render_advice(self, state: BattleState, advice: BattleAdvice, source_label: str) -> None:
        self.lbl_status.setText(f"{source_label} | {state.timestamp}")

        su = state.self_unit
        eu = state.enemy_unit
        matchup_lines = [
            f"<b>我方</b>: {advice.self_name} ({'/'.join(advice.self_types)}) Lv.{su.level} | "
            f"HP {su.hp_current or '?'}/{su.hp_max or '?'} | 能量 ★{su.energy if su.energy is not None else '?'}",
            f"<b>敌方</b>: {advice.enemy_name} ({'/'.join(advice.enemy_types)}) Lv.{eu.level} | "
            f"HP {eu.hp_percent if eu.hp_percent is not None else '?'}% | 能量 ★{eu.energy if eu.energy is not None else '?'}",
            f"<b>速度线</b>: {advice.speed_comparison}",
            *[f"• {n}" for n in advice.matchup_notes],
        ]
        self.lbl_matchup.setText("<br>".join(matchup_lines))

        self.lbl_summary.setText(advice.summary)
        skill_lines: list[str] = []
        for idx, ev in enumerate(advice.skill_evaluations, 1):
            badge = f"[{ev.type_mult:g}x]" if ev.type_mult is not None else f"[{ev.category}]"
            pwr = f"威力{ev.live_power}" if ev.live_power else "无威力"
            skill_lines.append(
                f"<b>{idx}. 按键[{ev.slot}] {ev.name}</b> {badge} (★{ev.cost}, {pwr})<br>"
                f"&nbsp;&nbsp;&nbsp;{ev.reason}"
            )
        self.lbl_skills.setText("<br><br>".join(skill_lines) if skill_lines else "未识别到技能栏")

        intel_lines: list[str] = []
        for s in advice.inferred_sets:
            unrev = "、".join(s.unrevealed_skills) if s.unrevealed_skills else "已全部暴露"
            intel_lines.append(
                f"<b>{s.set_name}</b> ({s.probability * 100:.0f}%)<br>"
                f"&nbsp;&nbsp;未暴露技能: {unrev}<br>"
                f"&nbsp;&nbsp;注意: {s.threat_note}"
            )
        if advice.enemy_top_threats:
            intel_lines.append("<b>对我方主要伤害威胁:</b>")
            for t in advice.enemy_top_threats:
                avail = "可用" if t["usable_now"] else "能量不足"
                intel_lines.append(
                    f"&nbsp;&nbsp;• {t['skill']} (★{t['cost']}, {avail}, {t['type_mult']:g}x): "
                    f"{t['min_dmg']}~{t['max_dmg']} ({t['min_pct']}~{t['max_pct']}%)"
                )
        self.lbl_intel.setText("<br>".join(intel_lines) if intel_lines else "暂无该精灵的主流配招库记录")
