"""Build private, version-specific visual references for Maa's offline reader.

Only the declared screenshots, catalog, sprites and JSON preference table are
read. Nothing is executed from the game. Coordinates below describe source
crops for calibration, never destinations in a replay frame.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re

from PIL import Image


def sample(image):
    return list(image.convert("RGB").resize((24, 16), Image.Resampling.BOX).tobytes())


def rgb(path, size=None):
    with Image.open(path) as image:
        if size and image.size != size:
            raise ValueError(f"校准原图尺寸不符 {path.name}")
        return image.convert("RGB")


def preferences(file):
    if file.suffix == ".json":
        table = json.loads(file.read_text(encoding="utf-8"))
    else:
        # Only parse the static map following the single TABLES declaration.
        data = file.read_text(encoding="utf-8")
        found = list(re.finditer(r'\bTABLES\s*=\s*\{\s*"cards"\s*:\s*', data))
        if len(found) != 1:
            raise ValueError("缺少唯一的角色喜好表")
        table, _ = json.JSONDecoder().raw_decode(data, found[0].end())
    if not isinstance(table, dict) or not table or any(
        not re.fullmatch(r"1\d{4}", key) or not isinstance(values, list)
        or len(values) != 3 or any(type(v) is not int or not 80000 <= v < 90000 for v in values)
        or len(set(values)) != 3 for key, values in table.items()
    ):
        raise ValueError("角色喜好必须为三张不同的已知牌")
    return table


def make_library(args):
    table = preferences(args.likes)
    cards = {}
    for path in sorted(args.sprites.glob("card8????_sprite.png")):
        sprite = rgb(path, (225, 300))
        # The inner illustration avoids the bevel and rounded corners.
        art = sprite.resize((172, 229), Image.Resampling.BOX)
        cards[path.name[4:9]] = sample(art.crop((18, 20, 154, 209)))
    if not all(str(i) in cards for ids in table.values() for i in ids):
        raise ValueError("卡面库不完整")

    roles = {}
    for item in json.loads(args.catalog.read_text(encoding="utf-8")):
        role = str(item["id"])
        path = Path(item["path"])
        if hashlib.sha256(path.read_bytes()).hexdigest() != item["sha256"]:
            raise ValueError(f"角色卡面哈希不符 {role}")
        entry = roles.setdefault(role, dict(name=item["name"], likes=table.get(role), looks=[]))
        art = rgb(path).resize((154, 341), Image.Resampling.BOX)
        entry["looks"].append(dict(stripped=item["kind"] == "脱衣",
                                   pixels=sample(art.crop((13, 44, 143, 241)))))
    if not set(table).issubset(roles):
        raise ValueError("角色库与喜好表版本不一致")

    pages = []

    def page(source, kind, ink, anchor, checks, *, role=None, turn=0, card=None):
        image = rgb(source, (440, 130) if kind == "accelerate" else (1080, 1920))
        ax, ay, aw, ah = anchor
        patches = []
        for x, y, w, h in checks:
            crop = image.crop((x, y, x + w, y + h))
            patches.append(dict(offset=[x - ax, y - ay], size=[w, h], pixels=sample(crop)))
        pages.append(dict(kind=kind, role=role, turn=turn, card=card, ink=ink,
                          size=[aw, ah], checks=patches))

    # The rectangles identify stable features in this particular capture set.
    # Color segmentation in the reader discovers each anchor afresh.
    crew = args.crew
    page(crew / "roster.png", "roster", "light", (30, 207, 231, 72),
         [(60, 222, 168, 46), (15, 70, 320, 91), (979, 202, 80, 80)])
    page(crew / "detail.png", "detail", "light", (142, 1352, 795, 66),
         [(186, 205, 119, 55), (728, 1654, 217, 89), (308, 393, 342, 260)], role=10301)
    page(crew / "bond.png", "prompt", "gold", (574, 1048, 232, 72),
         [(633, 1060, 113, 50), (399, 863, 285, 67), (184, 206, 122, 55)], role=10301)

    def shot(n):
        return args.session / f"s{n}.png"

    page(shot(4), "list", "violet", (826, 571, 232, 71),
         [(827, 575, 202, 61), (118, 70, 329, 61), (343, 372, 365, 181)], role=10404)
    page(shot(5), "room", "gold", (406, 1781, 267, 71),
         [(456, 1795, 85, 47), (557, 1796, 91, 44), (120, 72, 325, 50),
          (336, 387, 375, 260)], role=10404)
    # Acceleration is always a stop. It must also be recognized in a button crop.
    page(args.fast, "accelerate", "gold", (127, 26, 267, 71),
         [(154, 39, 207, 47), (193, 37, 128, 50)])

    for turn, n in enumerate((7, 11, 15), 1):
        page(shot(n), "round", "gold", (424, 1328, 232, 71),
             [(493, 1340, 94, 49), (482, 690, 57, 79), (564, 700, 126, 69),
              (508, 1054, 64, 44), (226, 385, 470, 129), (115, 70, 338, 54)],
             role=10404, turn=turn)
        # Positive evaluation text differs for each card. Do not infer a hit
        # just from the blue background, next round or SUCCESS animation.
        page(shot(n + 2), "feedback", "aqua", (195, 296, 690, 172),
             [(376, 348, 104, 52), (586, 348, 104, 52), (347, 510, 346, 269)],
             role=10404, turn=turn, card=(80119, 80002, 80127)[turn - 1])
    page(shot(18), "settlement", "light", (643, 555, 61, 62),
         [(378, 545, 333, 87), (421, 1129, 244, 67), (460, 750, 132, 227)], role=10404)
    return dict(version=1, roles=roles, cards=cards, pages=pages)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("catalog", "likes", "sprites", "crew", "session", "fast", "out"):
        parser.add_argument("--" + field, type=Path, required=True)
    args = parser.parse_args()
    library = make_library(args)
    args.out.mkdir(parents=True, exist_ok=True)
    data = json.dumps(library, ensure_ascii=False, separators=(",", ":")).encode()
    path = args.out / "pet-library.json"
    path.write_bytes(data)
    print(f"角色 {len(library['roles'])}，喜好 {sum(bool(r['likes']) for r in library['roles'].values())}，"
          f"卡面 {len(library['cards'])}，页面 {len(library['pages'])}，"
          f"SHA-256 {hashlib.sha256(path.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
