"""Build a local index from extracted XXL card art. No network or game access."""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re
import struct
from PIL import Image


def catalog(root, names, stripped):
    """Texture2D contains the original canvas. Sprite exports may be trimmed."""
    rows = []
    for file in sorted(root.glob("ui_single_character_cs*_assets_all/cs*_tex.png")):
        match = re.fullmatch(r"cs(1\d{4})_(\d+)_tex.png", file.name)
        if not match:
            continue
        role, slot = map(int, match.groups())
        if file.parent.name != f"ui_single_character_cs{role}_assets_all":
            raise ValueError(f"角色目录和卡面编号不一致 {file.name}")
        with Image.open(file) as image:
            w, h = image.size
            if w != 256 or not 550 <= h <= 580:
                raise ValueError(f"卡面尺寸异常 {file.name}")
            image.verify()
        if not names.get(role):
            raise ValueError(f"角色名称缺失 {role}")
        kind = "初始" if slot == 0 else "脱衣" if (role, slot) in stripped else "其他造型"
        rows.append(dict(id=role, name=names[role], slot=slot, kind=kind,
                         path=str(file.resolve()), width=w, height=h,
                         sha256=hashlib.sha256(file.read_bytes()).hexdigest()))
    return rows


def tables(file):
    # Read only Unity localization objects, never user save files.
    import UnityPy
    for obj in UnityPy.load(str(file)).objects:
        if obj.type.name == "MonoBehaviour":
            data = obj.get_raw_data()
            length, = struct.unpack_from("<I", data, 28)
            if length <= 120:
                yield data[32:32 + length].decode(), data


def entries(data):
    # Unity serializes a 64-bit table id, byte length, UTF-8 text, 4-byte padding.
    for offset in range(0, len(data) - 12, 4):
        key, size = struct.unpack_from("<QI", data, offset)
        if not key or not 1 <= size <= 128 or offset + 12 + size > len(data):
            continue
        try:
            text = data[offset + 12:offset + 12 + size].decode()
        except UnicodeError:
            continue
        if text.isprintable():
            yield key, text


def one(root, pattern):
    files = list(root.rglob(pattern))
    if len(files) != 1:
        raise ValueError(f"预期一份 {pattern}，找到 {len(files)} 份。请指定单一版本。")
    return files[0]


def read_metadata(device):
    shared = dict(tables(one(device, "localization-remote-string_assets__*.bundle")))
    local = dict(tables(one(device, "localization-remote-string_assets_locale-zh-cn_*.bundle")))

    def lookup(table):
        labels = dict(entries(local[table + "_zh-CN"]))
        return {int(code): labels[key] for key, code in entries(shared[table + " Shared Data"])
                if key in labels and re.fullmatch(r"[0-9]{5}", code)}

    roles, items = lookup("角色名字表"), lookup("道具名稱表")
    return {k: v for k, v in roles.items() if 10000 <= k < 11000}, items


def original_textures(device):
    import UnityPy
    result = set()
    for pack in device.rglob("ui_single_character_cs1*.bundle"):
        for obj in UnityPy.load(str(pack)).objects:
            if obj.type.name == "Texture2D":
                data = obj.get_raw_data()
                size, = struct.unpack_from("<I", data)
                name = data[4:4+size].decode()
                if name in result:
                    raise ValueError(f"源包重复卡面 {name}")
                result.add(name)
    return result


def descriptors(rows, library):
    """Derived comparison samples stay in the private output directory."""
    import cv2
    import numpy as np

    def pixels(path):
        return cv2.imdecode(np.fromfile(path, dtype=np.uint8), cv2.IMREAD_COLOR)

    refs = library / "公开素材库" / "Higanoneko-MAAXXL" / "assets/resource/base/image/session"
    signatures = bytearray()
    for item in ("roster", "roster_sort", "mates"):
        frame = pixels(refs / (item + ".png"))
        signatures.extend(frame[::3, ::3].tobytes())
    for row in rows:
        # Exclude the badges at the top and the level and rarity at the bottom.
        scaled = cv2.resize(pixels(row["path"]), (154, 341), interpolation=cv2.INTER_AREA)
        signatures.extend(scaled[44:241:7, 13:143:5].tobytes())
    return signatures


def build(source, output):
    import UnityPy
    UnityPy.config.FALLBACK_UNITY_VERSION = "2022.3.22f1"
    device = source / "device_files"
    images = source / "图片素材" / "device_ui"
    roles, items = read_metadata(device)
    variants = {(role, 1) for role in roles
                if items.get(26000 + role, "").endswith("脱衣")
                or any(device.rglob(f"spine_character_{role}_1-r18_*.bundle"))}
    rows = catalog(images, roles, variants)
    original = original_textures(device)
    keys = {f"cs{r['id']}_{r['slot']}" for r in rows}
    if not original or original != keys or len(keys) != len(rows):
        raise ValueError(f"卡图与源包不符，缺少 {sorted(original-keys)}，多出 {sorted(keys-original)}")
    if {r["id"] for r in rows if r["slot"] == 0} != roles.keys():
        raise ValueError("角色名表与初始造型未一一对应")
    for r in rows:
        slot, role = r["slot"], r["id"]
        r["label"] = r["kind"] if r["kind"] != "其他造型" else f"造型 {slot}"
        # Extra outfits can skip indices. Never infer the name from list position.
        if slot == 2 and items.get(27000 + role) == "五星造型":
            r["label"] = "五星造型"
    output.mkdir(parents=True, exist_ok=True)
    (output / "reference.bin").write_bytes(descriptors(rows, source.parent))
    with (output / "cards.csv").open("w", encoding="utf-8-sig", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    (output / "cards.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1), "utf-8")
    gallery = Path(__file__).with_name("gallery.html").read_text("utf-8")
    data = [{**{k: r[k] for k in ("id", "slot", "name", "kind", "label")},
             "url": Path(r["path"]).as_uri()} for r in rows]
    (output / "index.html").write_text(
        gallery.replace("__DATA__", json.dumps(data, ensure_ascii=False).replace("<", r"\u003c")), "utf-8")
    print(f"原包 {len(original)} 张，图鉴 {len(roles)} 人，{dict(Counter(r['kind'] for r in rows))}")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="游戏本体解包目录")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.source, args.output)

