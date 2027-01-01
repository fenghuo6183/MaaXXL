"""Publish the newest local delivery ZIP to the fixed GitHub stable releases."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile

ROOT = Path(__file__).resolve().parents[1]
REPO = "fenghuo6183/MaaXXL"
PACKAGE = re.compile(r"MaaXXL-([0-9]{6,})-[0-9]{8}-[0-9]{6}-[0-9a-f]{12}\.zip")
CHANNELS = (
    ("program-stable", "program", "program.json", "MaaXXL.exe", "MaaXXL 程序稳定版"),
    ("resources-stable", "resources", "resources.json", "MaaXXL-resources.zip", "MaaXXL 资源稳定版"),
)


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, encoding="utf-8").strip()


def project_root():
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    if common.name != ".git" or not common.is_dir():
        raise RuntimeError("无法确认项目根目录")
    return common.parent


def package_number(path):
    match = PACKAGE.fullmatch(path.name)
    if not match or path.is_symlink() or not path.is_file():
        return 0
    try:
        with ZipFile(path) as archive:
            if archive.comment == f"MaaXXL/local-package/v1/{path.name}".encode("ascii"):
                return int(match[1])
    except BadZipFile:
        pass
    return 0


def latest_package(complete):
    numbered = [(number, path) for path in complete.iterdir() if (number := package_number(path))]
    if not numbered:
        raise RuntimeError("完成目录中没有可发布的交付包")
    return max(numbered, key=lambda item: item[0])[1]


def gh(*args):
    result = subprocess.run(["gh", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or result.stdout.strip() or "gh 命令失败")
    return result.stdout


def release_exists(tag):
    result = subprocess.run(
        ["gh", "api", f"repos/{REPO}/releases/tags/{tag}"],
        cwd=ROOT, capture_output=True, text=True, encoding="utf-8",
    )
    if result.returncode == 0:
        return True
    if "HTTP 404" in result.stderr:
        return False
    raise RuntimeError(result.stderr.strip() or "无法查询 GitHub 发布")


def stage_channel(folder, archive, tag, kind, manifest_name, asset_name, title):
    manifest_bytes = archive.read(manifest_name)
    asset = archive.read(asset_name)
    manifest = json.loads(manifest_bytes)
    version = str(manifest.get("version", ""))
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"{manifest_name} 的版本号不是正式版本")
    if (manifest.get("kind") != kind or manifest.get("size") != len(asset)
            or manifest.get("sha256") != hashlib.sha256(asset).hexdigest()):
        raise ValueError(f"{asset_name} 与更新清单不匹配")
    if kind == "resources":
        with ZipFile(io.BytesIO(asset)) as pack:
            if pack.read("VERSION").decode("utf-8") != version:
                raise ValueError("资源包 VERSION 与 resources.json 不一致")
    else:
        if not asset.startswith(b"MZ"):
            raise ValueError("MaaXXL.exe 不是 Windows 程序")
    staged = folder / kind
    staged.mkdir()
    manifest_path = staged / manifest_name
    asset_path = staged / asset_name
    manifest_path.write_bytes(manifest_bytes)
    asset_path.write_bytes(asset)
    return (tag, kind, version, manifest_name, asset_name, title, manifest_path, asset_path)


def notes(manifest_name, asset_name):
    return (
        f"MaaXXL 固定稳定更新通道。客户端只读取本标签下的 {manifest_name} 与 {asset_name}；"
        "实际版本以清单中的 version 为准。本发布不使用自定义下载地址。"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", nargs="?", type=Path, help="交付 ZIP；省略时使用完成目录中保存序号最新的一包")
    parser.add_argument("--dry-run", action="store_true", help="只校验并显示将发布的版本，不访问或修改 GitHub")
    args = parser.parse_args()
    project = project_root()
    package = args.package.resolve() if args.package else latest_package(project / "完成")
    if not package.is_file():
        raise FileNotFoundError(package)
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        with ZipFile(package) as archive:
            if archive.testzip() is not None:
                raise BadZipFile(f"{package.name} 回读校验失败")
            staged = [stage_channel(folder, archive, *channel) for channel in CHANNELS]
        print(f"package {package.name}")
        if args.dry_run:
            for tag, kind, version, *_ in staged:
                print(f"{tag} {kind} v{version}")
            return
        for tag, kind, version, manifest_name, asset_name, title, manifest_path, asset_path in staged:
            if release_exists(tag):
                gh("release", "upload", tag, str(manifest_path), str(asset_path),
                   "--repo", REPO, "--clobber")
                action = "updated"
            else:
                gh("release", "create", tag, str(manifest_path), str(asset_path),
                   "--repo", REPO, "--title", title, "--notes", notes(manifest_name, asset_name),
                   "--latest=false")
                action = "created"
            print(f"{action} {tag} {kind} v{version}")


if __name__ == "__main__":
    main()

