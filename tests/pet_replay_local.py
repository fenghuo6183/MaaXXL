"""Opt-in native replay tests with locally held images. Never invokes ADB."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image, ImageDraw


def verify(exe, library, crew, session, fast):
    seq = [7, 9, 11, 13, 15, 17, 18]
    count = 0
    with tempfile.TemporaryDirectory(prefix="MaaPet-") as scratch:
        root = Path(scratch)
        shutil.copyfile(library, root / "pet-library.json")

        def capture(key, scale=1, offset=(0, 0), edit=None):
            nonlocal serial
            serial += 1
            path = root / f"frame-{serial}.png"
            src = (session / f"s{key}.png" if isinstance(key, int) else
                   crew / (key + ".png") if isinstance(key, str) else key)
            if (scale, offset, edit) == (1, (0, 0), None):
                shutil.copyfile(src, path)
            else:
                with Image.open(src) as original:
                    a = original.convert("RGB")
                if edit:
                    edit(a)
                size = tuple(round(d * scale) for d in a.size)
                a = a.resize(size, Image.Resampling.LANCZOS)
                canvas = Image.new("RGB", (size[0]+offset[0]+64, size[1]+offset[1]+91), (61, 52, 79))
                canvas.paste(a, offset)
                canvas.save(path, compress_level=1)
            return path.name

        serial = 0

        def check(label, paths, role=10404, *, rounds=True, pairs=True, expected=(), page=None, ok=False):
            nonlocal count
            out = root / f"report-{count}.json"
            frames = [p for p in paths for _ in range(2 if pairs else 1)]
            manifest = root / "plan.json"
            manifest.write_text(json.dumps(dict(role=role, rounds=rounds, frames=frames)), encoding="utf-8")
            result = subprocess.run([exe, "--pet-replay", manifest, out], timeout=60, check=False)
            report = json.loads(out.read_text(encoding="utf-8"))
            actions = [(e["action"], e["card"]) for e in report["events"] if e["target"] is not None]
            assert actions == list(expected), (label, report)
            assert (result.returncode, report["stopped"]) == ((0, False) if ok else (2, True)), (label, report)
            if page:
                assert report["events"][-1]["page"] == page, (label, report)
            count += 1
            print("PASS", label, report["status"], flush=True)
            return report

        expected = [("confirm", i) for i in (80119, 80002, 80127)]
        originals = [capture(key) for key in seq]
        draw = capture(session / "fin_08.png")
        accelerate = capture(fast)
        for k, pos in [(1, (0, 0)), (2/3, (165, 37)), (1.17, (47, 127)), (.82, (211, 163)), (.5, (211, 163))]:
            inputs = originals if k == 1 else [capture(f, k, pos) for f in seq]
            report = check(f"三卡 {k:.3f}", inputs+[draw, accelerate], expected=expected, page="settlement", ok=True)
            assert report["hits"] == [80119, 80002, 80127] and "待核实" in report["status"]
            for e, x in zip(report["events"][::2], (540, 540, 290)):
                for actual, point in [(e["card_center"], (x, 931)), (e["target"], (540, 1363))]:
                    assert all(abs(u - (z*k+delta)) <= 2 for u, z, delta in zip(actual, point, pos)), e

        for key, role, page in [("roster", 10301, "roster"), ("back2", 10302, "roster"),
                                ("detail", 10301, "detail"), ("bond", 10301, "prompt"),
                                (4, 10404, "list"), (5, 10404, "room")]:
            report = check(key, [capture(key)], role, page=page, ok=True)
            if page == "roster":
                assert "所有权未知" in report["status"]
        check("角色移位", [capture("back2", 2/3, (143, 57))], 10302, page="roster", ok=True)
        report = check("无三卡资料", [capture("roster")], 10202, page="roster", ok=True)
        assert "无可靠" in report["status"]
        check("角色不在当前列表", [capture("roster")])
        check("详情错人", [capture("detail")], 10302)
        check("错人开局", originals, 10301)
        check("没有授权对局回放", originals, rounds=False)
        check("加速图块", [accelerate], page="accelerate", ok=True)
        check("结算后抽牌", [draw], page="room", ok=True)
        check("未亮牌", [capture(6)])
        check("未知过渡", [capture(8)])
        check("单独结算", [originals[-1]])
        check("缺反馈", [originals[0], originals[2]], expected=expected[:1])
        check("反馈错误", [originals[0], originals[3]], expected=expected[:1])
        check("跳回合", originals[:2]+[originals[4]], expected=expected[:1])
        check("三次命中后加速", originals[:-1]+[accelerate, draw], expected=expected, page="accelerate", ok=True)
        check("三次命中后仍可抽牌", originals[:-1]+[draw, originals[0]], expected=expected, page="room", ok=True)
        check("重帧", [originals[0]]*4, expected=expected[:1])
        check("移动未稳定", [originals[0], capture(7, 1, (53, 98))], pairs=False)
        check("单帧反馈不能放行", [originals[0]]*2+originals[1:3]+[originals[2]], pairs=False, expected=expected[:1])
        check("中途回到房间", [originals[0], draw], expected=expected[:1])
        check("反馈未知", [originals[0], capture(10), originals[2]], expected=expected[:1])

        def cover(rect):
            return lambda a: ImageDraw.Draw(a).rectangle(rect, (21, 21, 21))

        for name, rect in [("遮挡确认", (480, 1335, 598, 1390)), ("遮挡卡心", (506, 893, 568, 970)),
                           ("遮挡身份", (220, 366, 696, 526)), ("遮挡回合", (477, 690, 552, 776)),
                           ("遮挡箭头", (504, 1053, 570, 1099)), ("遮挡选框", (443, 804, 639, 827))]:
            check(name, [capture(7, edit=cover(rect))])
        check("遮挡角色", [capture("roster", edit=cover((49, 372, 161, 506)))], 10301)

        def duplicate(a):
            a.paste(a.crop((197, 810, 383, 1053)), (697, 810))

        check("重复卡面", [capture(7, edit=duplicate)])

        def swap(a):
            left = a.crop((190, 805, 390, 1055))
            right = a.crop((440, 805, 640, 1055))
            a.paste(left, (440, 805))
            a.paste(right, (190, 805))

        moved = check("相同选中牌移动到左侧", [capture(7, edit=swap)], expected=expected[:1])
        assert abs(moved["events"][0]["card_center"][0] - 290) <= 1
        # Force the initial highlight onto a known wrong card. Follow the
        # independently captured blue border before emitting a confirmation.
        with Image.open(session / "card80001.png") as source:
            wrong = source.convert("RGB").resize((172, 229), Image.Resampling.BOX).crop((14, 16, 158, 213))

        def wrong_first(a):
            a.paste(a.crop((468, 833, 612, 1030)), (218, 833))
            a.paste(wrong, (468, 833))

        def corrected(a):
            swap(a)
            a.paste(wrong, (468, 833))

        first = capture(7, edit=wrong_first)
        second = capture(7, edit=corrected)
        change = [("select", 80119)]
        check("未切换选框不能确认", [first]*3, expected=change)
        changed = check("改选后必须复读再确认", [first, second]+originals[1:],
                        expected=change+expected, page="settlement", ok=True)
        assert changed["events"][0]["target"] == [290, 931]
        assert changed["events"][1]["frame"] == 4
        doubled = root / "duplicate-window.png"
        with Image.open(session / "s7.png") as src:
            canvas = Image.new("RGB", (src.width*2, src.height))
            canvas.paste(src)
            canvas.paste(src, (src.width, 0))
            canvas.save(doubled, compress_level=1)
        check("同屏两窗口歧义", [doubled.name])
        check("变化后重新稳定", [originals[0]]+[capture(7, 1, (53, 98))]*2,
              pairs=False, expected=expected[:1])
        check("加速缩小移位", [capture(fast, 2/3, (81, 74))], page="accelerate", ok=True)
        check("整页加速拦截", [capture(5, edit=lambda a: a.paste(Image.open(fast), (279, 1755)))],
              page="accelerate", ok=True)
        check("未稳定时出现未知页", [originals[0], capture(6), originals[0]], pairs=False)
        print(f"{count} 项离线回放通过")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "library", "crew", "session", "fast"):
        parser.add_argument("--"+name, type=Path, required=True)
    verify(**vars(parser.parse_args()))
