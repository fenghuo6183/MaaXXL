"""Generate the simplified and traditional Chinese desktop demos."""
import json
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

LANGUAGES = {
    "zh-Hans": ("msyh.ttc", "日常任务", "领取", "已领取", "未完成", "购买", "加载中"),
    "zh-Hant": ("msjh.ttc", "登入獎勵", "領取", "已領取", "未完成", "購買", "載入中"),
}
STATES = ["claimable", "claimed", "incomplete", "paid"]
FONTS = Path(os.environ["WINDIR"]) / "Fonts"


def generate(folder, lang):
    folder.mkdir(parents=True, exist_ok=True)
    face, title, *labels = LANGUAGES[lang]
    portrait = lang == "zh-Hant"
    w, h = (720, 1024) if portrait else (1280, 720)
    gap = (h - 200) // 5
    anchors = [[44, 48, 314, 66], [w-236, 52, 192, 58]]
    buttons = [[w-286, 153+i*gap, 224, 68] for i in range(5)]
    config = dict(version=1, source="synthetic", language=lang, page="login" if portrait else "daily",
                  canvas=[w, h], anchors=anchors, buttons=buttons)
    (folder / "profile.json").write_text(json.dumps(config, indent=2), encoding="utf-8")
    heading = ImageFont.truetype(str(FONTS / face), 42)
    label = ImageFont.truetype(str(FONTS / face), 31)
    small = ImageFont.truetype(str(FONTS / face), 23)
    number = ImageFont.truetype(str(FONTS / "segoeuib.ttf"), 35)
    for training in (True, False):
        # Render two distinct scenes, including different progress bars and button order.
        im = Image.new("RGB", (w, h), "#11233b" if training else "#12243c")
        d = ImageDraw.Draw(im)
        d.text((52, 80), title, font=heading, fill="white", anchor="lm")
        d.rounded_rectangle((w-233, 55, w-47, 106), 24, outline="#78e1c7", width=2)
        badge = "繁體中文範例" if portrait else "简体中文示例"
        d.text((w-140, 79), badge, font=small, fill="#89e8cb", anchor="mm")
        for i, (x, y, bw, bh) in enumerate(buttons):
            j = [2, 3, 1, 0, 4][i] if training else i
            d.rounded_rectangle((44, y-13, w-44, y+bh+13), 18, fill="#223955")
            d.text((76, y+32), f"{i+1:02}", anchor="lm", font=number, fill="#eaedf3")
            end = x-45
            d.rounded_rectangle((162, y+29, end, y+39), 5, fill="#405975")
            frac = [1, 1, .55, .75, .3][j]
            d.rounded_rectangle((162, y+29, 162+(end-162)*frac, y+39), 5, fill="#73b9ed")
            color = ["#79e1c4", "#c9d8e9", "#a8c5ef", "#ffbf85", "#758ba5"][j]
            d.rounded_rectangle((x, y, x+bw-1, y+bh-1), 14, fill=color)
            d.text((x+bw//2, y+32), labels[j], font=label, fill="#102439", anchor="mm")
            if training and j < len(STATES):
                im.crop((x, y, x+bw, y+bh)).save(folder / (STATES[j]+".png"))
        note = "合成畫面 · 僅供測試" if portrait else "合成画面 · 仅供测试"
        d.text((52, h-43), note, font=small, fill="#adc0d9", anchor="lm")
        if training:
            for n, (x,y,a,b) in enumerate(anchors, 1):
                im.crop((x,y,x+a,y+b)).save(folder / f"anchor{n}.png")
        else:
            im.point(lambda v: min(255, v+2)).save(folder / "sample.png")
            d.rectangle((w-240, 44, w-37, 120), fill="#11233b")
            im.save(folder / "wrong-page.png")


if __name__ == "__main__":
    root = Path("dist/demo")
    if root.exists() and any(p.name not in LANGUAGES for p in root.iterdir()):
        raise SystemExit("dist/demo 含有其他内容。请先移到本机备份目录，再生成中文示例。")
    for code in LANGUAGES:
        generate(root / code, code)
    print("已生成简体中文和繁体中文合成示例，保存在 dist/demo。")
