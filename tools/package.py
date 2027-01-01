"""Build MaaXXL and keep the three most recent local delivery ZIPs."""

from contextlib import contextmanager
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = re.compile(r"MaaXXL-([0-9]{6,})-[0-9]{8}-[0-9]{6}-[0-9a-f]{12}\.zip")
KEEP = 3


@contextmanager
def delivery_lock(project):
    # All Git worktrees share this lock. Closing the handle releases it on exit.
    build = project / "build"
    build.mkdir(exist_ok=True)
    with (build / "MaaXXL-package.lock").open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def marker(name):
    return f"MaaXXL/local-package/v1/{name}".encode("ascii")


def package_number(path):
    match = PACKAGE.fullmatch(path.name)
    if not match or path.is_symlink() or not path.is_file():
        return 0
    try:
        with ZipFile(path) as archive:
            if archive.comment == marker(path.name):
                return int(match[1])
    except BadZipFile:
        pass
    return 0


def save_package(project, executable, revision):
    binary = executable.read_bytes()
    if not binary.startswith(b"MZ"):
        raise ValueError("缺少有效的 Windows 程序，保留旧包")
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("无效的源码提交号")
    digest = hashlib.sha256(binary).hexdigest()
    notes = f"""# MaaXXL · Windows x64

解压到独立文件夹，双击 MaaXXL.exe。首次运行前请查看项目说明。
如需回退，请退出程序，再解压并运行保留的上一版。各版本共用本机用户设置。

- 源码提交 `{revision}`
- MaaXXL.exe SHA-256 `{digest}`
- 项目来源及许可见 NOTICE 和 LICENSE。游戏素材版权归原权利方所有。
"""
    files = {
        "MaaXXL.exe": binary,
        "README.md": notes.encode("utf-8"),
        "LICENSE": (ROOT / "LICENSE").read_bytes(),
        "NOTICE": (ROOT / "NOTICE").read_bytes(),
    }
    with delivery_lock(project):
        return publish(project / "完成", revision, files)


def publish(output, revision, files):
    output.mkdir(exist_ok=True)
    if output.resolve() != output.parent.resolve() / output.name:
        raise ValueError("完成目录被重定向，已停止写入和清理")
    previous = sorted((n, path) for path in output.iterdir() if (n := package_number(path)))
    number = previous[-1][0] + 1 if previous else 1
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    final = output / f"MaaXXL-{number:06d}-{stamp}-{revision[:12]}.zip"
    if final.exists() or final.is_symlink():
        raise FileExistsError(final)
    with tempfile.NamedTemporaryFile(dir=output, delete=False, suffix=".tmp") as temp:
        pending = Path(temp.name)
    try:
        with ZipFile(pending, "w", ZIP_DEFLATED) as archive:
            archive.comment = marker(final.name)
            for name, data in files.items():
                archive.writestr(name, data)
        with ZipFile(pending) as archive:
            if archive.comment != marker(final.name) or any(
                archive.read(name) != data for name, data in files.items()
            ):
                raise BadZipFile("新包回读校验失败")
        pending.rename(final)
    finally:
        pending.unlink(missing_ok=True)

    excess = max(0, len(previous) + 1 - KEEP)
    for n, old in previous[:excess]:
        if package_number(old) == n:
            old.unlink()
    return final


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, encoding="utf-8").strip()


def clean_revision():
    if git("status", "--porcelain"):
        raise RuntimeError("请从已提交、工作区干净的交付版本打包")
    return git("rev-parse", "HEAD")


def build():
    # Use the actual Cargo artifact even if CARGO_BUILD_TARGET is configured.
    result = subprocess.run(
        ["cargo", "build", "--release", "--locked", "--offline", "--bin", "maa-xxl",
         "--target-dir", str(ROOT / "target"), "--message-format=json-render-diagnostics"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if (message["reason"] == "compiler-artifact" and message["target"]["name"] == "maa-xxl"
                and message.get("executable")):
            return Path(message["executable"])
    raise RuntimeError("Cargo 没有返回 MaaXXL 可执行文件")


def main():
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    if common.name != ".git" or not common.is_dir():
        raise RuntimeError("无法确认项目根目录")
    revision = clean_revision()
    executable = build()
    if clean_revision() != revision:
        raise RuntimeError("构建期间版本已更换，保留旧包")
    final = save_package(common.parent, executable, revision)
    print(final)
    print("ZIP SHA-256", hashlib.sha256(final.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
