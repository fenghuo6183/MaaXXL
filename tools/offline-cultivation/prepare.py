"""Apply the three-card fix only to the known 1.7.3 build 19 offline script."""
from hashlib import sha256
from pathlib import Path

BASE = "510efdaf7dc483a69b0c70a585b887bf123c31df2229e2a8e30df9408b7c5a64"


def patch(source: bytes) -> bytes:
    if sha256(source).hexdigest() != BASE:
        raise ValueError("需要离线版 1.7.3 构建 19 的原始业务脚本")

    def replace_block(start, end, replacement):
        nonlocal source
        if source.count(start) != 1 or source.count(end) != 1:
            raise ValueError("培欲业务入口不唯一，原包未改动")
        left = source.index(start)
        right = source.index(end, left + len(start))
        source = source[:left] + replacement + source[right:]

    newline = b"\r\n" if b"  function handleYiff(ctx, G, body, tail) {\r\n" in source else b"\n"
    helpers = Path(__file__).with_name("cultivation.js").read_bytes()
    marker = b"  function handleYiff(ctx, G, body, tail) {"
    login = b"        if (!gch) continue;"
    if source.count(marker) != 1 or source.count(login) != 1:
        raise ValueError("未定位到唯一角色载入或培欲入口")
    source = source.replace(marker, newline.join(helpers.splitlines()) + newline * 2 + marker)
    source = source.replace(login, login + newline + b"        syncCardUnlock(gch);")
    # Both passive bond rewards and the offline max-bond action used to set
    # the same client flag. Neither is evidence of a perfect card game.
    edits = (
        (b"ch.flag = ((ch.flag || 0) | 16) >>> 0;", b"syncCardUnlock(ch);"),
        (b"ch.flag = ((ch.flag || 64) | 16) >>> 0;",
         b"ch.flag = (((ch.flag || 64) & ~16) | (ch.femdom.perfectRound === true ? 16 : 0)) >>> 0;"),
        (b"      if (!fchar) {",
         b"      if (!fchar || !takeRound(G.yiff, fidx, fchar)) {"),
        (b" + fidx + ' no bound char'", b" + fidx + ' no matching round'"),
    )
    for old, new in edits:
        if source.count(old) != 1:
            raise ValueError("未定位到唯一结算或契合度标记入口")
        source = source.replace(old, new)
    replace_block(b"      var sroom = findBound(bound, sidx);",
                  b"    if (tail === 'femdom/finish') {",
                  b"      return startCultivation(G, sidx, skip);" + newline + b"    }" + newline * 2)
    replace_block(b"      var correct = 0, pc, cards2 =",
                  b"      var gained = 5000 + 5000 * correct;",
                  b"      var correct = recordAnswers(ch, played), i2;" + newline)
    replace_block(b"      // card pool: persist opened/played flags",
                  b"      log(ctx, 'FEMDOM FINISH idx=' + fidx + ' char='", b"")
    return source
