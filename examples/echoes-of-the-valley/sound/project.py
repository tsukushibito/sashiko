"""Project entry point used by tools/sashiko-audio-studio/produce.py."""
from guardian import guardian
from home import home
from meadow import meadow
from resonance import effects

TITLE = "残響の谷"
SONGS = [(meadow, -23), (guardian, -21), (home, -23)]
AMBIENCE = ["wind"]
ROLES = {"meadow": "探索", "guardian": "守護者", "home": "帰路", "effects": "効果音"}
# Isolate the static endpoints of the in-game fades in src/audio/score.rs.
PRESETS = {"meadow": {"野原": {"hearth": 1, "petals": 1}, "キャンプ": {"hearth": 1, "petals": 0},
                      "響石の近く": {"hearth": .2, "petals": 0}}}
LABELS = {
    **{f"{name}{i}": f"{title}・{'左' if i % 2 == 0 else '右'} {i//2+1}"
       for name, title in [("grass", "草地"), ("grit", "砂礫"), ("rock", "石畳")]
       for i in range(6)},
    **{f"dodge{i}": f"回避 {i+1}" for i in range(3)},
    "leap": "跳躍", "land": "着地", "warning": "予兆", "strike": "衝撃", "hurt": "負傷",
    "stone0": "響石・ソ", "stone1": "響石・シ", "stone2": "響石・レ",
    "echo0": "共鳴 1", "echo1": "共鳴 2", "passage": "石の舟", "miss": "不一致",
    "award": "紋章", "seal": "封印", "release": "解放", "relic": "遺物", "finale": "帰還",
    "move": "選択", "enter": "決定", "back": "戻る", "wind": "谷風と鳥",
}

# Review transitions and relative levels in a single pass. Time in seconds.
REEL = [
    (0, "wind"), (.4, "grass0"), (.81, "grass1"), (1.22, "grass2"),
    (1.66, "grit3"), (2.07, "grit4"), (2.48, "grit5"), (2.97, "rock2"),
    (3.41, "rock3"), (3.89, "leap"), (4.56, "land"), (5.35, "echo0"),
    (8.4, "stone1"), (9., "stone0"), (9.6, "stone2"), (10.2, "stone0"),
    (10.8, "stone1"), (11.46, "passage"), (15.65, "warning"), (16.46, "dodge1"),
    (16.7, "strike"), (17.53, "seal"), (19.45, "release"), (22.35, "relic"),
    (25.5, "move"), (25.8, "move"), (26.25, "enter"), (27.1, "finale"),
]
