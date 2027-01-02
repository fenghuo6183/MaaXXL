"""Replay the package's standalone growth routes with in-memory saves only."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
from subprocess import run
from zipfile import ZipFile

from prepare import BASE, patch

HERE = Path(__file__).resolve().parent


def script(apk):
    with ZipFile(apk) as archive:
        return archive.read("assets/gadget.js")


def check(source):
    run(["node", "--check", "-"], input=source, check=True)
    adventure = source.index(b"var __adventureRouteImpl =")
    start = source.index(b"var growthRoute = (function () {")
    end_marker = b"  return growthRoute;"
    end = source.index(b"})();", source.index(end_marker, start)) + len(b"})();")
    table = source.split(b"var TABLES = ", 1)[1].split(b";", 1)[0]
    test = (HERE / "backend.test.cjs").read_bytes()
    run(["node", "-"], input=b"const data = " + table + b";\n" +
        source[adventure:end] + b"\n" + test, check=True)


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("original", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--baseline", action="store_true")
    mode.add_argument("--built", type=Path)
    args = parser.parse_args()
    raw = script(args.original)
    if sha256(raw).hexdigest() != BASE:
        raise ValueError("原包业务脚本与离线版 1.7.3 构建 19 不一致")
    if args.baseline:
        check(raw)
    else:
        source = patch(raw)
        if args.built:
            actual = script(args.built)
            if actual.rstrip(b" ") != source.rstrip(b" "):
                raise ValueError("成品业务脚本与修复结果不一致")
            source = actual
        check(source)
