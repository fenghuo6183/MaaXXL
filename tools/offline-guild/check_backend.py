"""Exercise the actual offline mission module without executing the Android host."""
from argparse import ArgumentParser
from pathlib import Path
from subprocess import run
from zipfile import ZipFile

from prepare import add_guild

HERE = Path(__file__).resolve().parent


def check(apk: Path) -> None:
    with ZipFile(apk) as archive:
        source = add_guild(archive.read("assets/gadget.js")).decode("utf-8")
    run(["node", "--check", "-"], input=source.encode(), check=True)
    start = source.index("var __adventureRouteImpl =")
    end = source.index("// growth.js", start)
    backend = source[start:end]
    logic = (HERE / "guild.js").read_text(encoding="utf-8")
    test = (HERE / "backend.test.cjs").read_text(encoding="utf-8")
    run(["node", "-"], input="\n".join([logic, backend, test]).encode(), check=True)


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("apk", type=Path)
    check(parser.parse_args().apk)
