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
PACK_FILE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}\.zip")
PACK_ID = re.compile(r"[a-z0-9][a-z0-9_-]{0,31}")
MAX_RESOURCE_BYTES = 16 * 1024 * 1024
CHANNELS = (
    ("program-stable", "program", "MaaXXL 程序稳定版"),
    ("resources-stable", "resources", "MaaXXL 资源稳定版"),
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


def validate_version(value):
    if not isinstance(value, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", value):
        raise ValueError("清单的版本号不是正式版本")
    return value


def write_staged(staged, name, data):
    target = staged / name
    if target.exists():
        raise ValueError("发布暂存目录出现重复文件")
    target.write_bytes(data)
    return target


def stage_record(tag, kind, title, manifest_name, manifest_bytes, versions, assets):
    staged = assets["staged"]
    manifest_path = write_staged(staged, manifest_name, manifest_bytes)
    paths = [manifest_path]
    for name, data in assets["files"]:
        paths.append(write_staged(staged, name, data))
    return (tag, kind, title, versions, manifest_name, [name for name, _ in assets["files"]], paths)


def read_resource(archive, name):
    """Read a resource deliverable from resource/ with legacy flat ZIP fallback."""
    for member in (f"resource/{name}", name):
        try:
            return archive.read(member)
        except KeyError:
            continue
    raise KeyError(name)


def stage_program(folder, archive, tag, kind, title):
    manifest_name, asset_name = "program.json", "MaaXXL.exe"
    manifest_bytes = archive.read(manifest_name)
    asset = archive.read(asset_name)
    manifest = json.loads(manifest_bytes)
    version = validate_version(manifest.get("version"))
    if (set(manifest) != {"kind", "version", "size", "sha256"}
            or manifest.get("kind") != kind or manifest.get("size") != len(asset)
            or manifest.get("sha256") != hashlib.sha256(asset).hexdigest()):
        raise ValueError(f"{asset_name} 与更新清单不匹配")
    if not asset.startswith(b"MZ"):
        raise ValueError("MaaXXL.exe 不是 Windows 程序")
    staged = folder / kind
    staged.mkdir()
    return stage_record(tag, kind, title, manifest_name, manifest_bytes, [version],
                        {"staged": staged, "files": [(asset_name, asset)]})


def stage_resources(folder, archive, tag, kind, title):
    manifest_name = "resources.json"
    manifest_bytes = read_resource(archive, manifest_name)
    manifest = json.loads(manifest_bytes)
    if manifest.get("kind") != kind:
        raise ValueError("resources.json 的类型不是 resources")
    packs = manifest.get("packs")
    if not isinstance(packs, list) or not 1 <= len(packs) <= 16:
        raise ValueError("资源清单的包列表为空或超出数量上限")
    staged = folder / kind
    staged.mkdir()
    files = []
    entry_ids = set()
    entry_files = set()
    versions = []
    for pack in packs:
        if not isinstance(pack, dict):
            raise ValueError("资源清单项格式错误")
        pack_id = pack.get("id")
        name = pack.get("name")
        version = validate_version(pack.get("version"))
        file = pack.get("file")
        size = pack.get("size")
        digest = pack.get("sha256")
        if (not isinstance(pack_id, str) or not PACK_ID.fullmatch(pack_id) or pack_id in entry_ids):
            raise ValueError("资源包标识无效或重复")
        entry_ids.add(pack_id)
        if (not isinstance(name, str) or not 1 <= len(name) <= 40
                or name != name.strip() or any(ord(c) < 32 or ord(c) == 127 for c in name)):
            raise ValueError("资源包名称无效")
        if (not isinstance(file, str) or not PACK_FILE.fullmatch(file) or file.startswith('.')
                or '..' in file or file in entry_files):
            raise ValueError("资源包文件名无效或重复")
        entry_files.add(file)
        if (not isinstance(size, int) or isinstance(size, bool)
                or not 1 <= size <= MAX_RESOURCE_BYTES
                or not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest)):
            raise ValueError("资源包大小或摘要无效")
        try:
            data = read_resource(archive, file)
        except KeyError as error:
            raise ValueError(f"交付包缺少资源文件 {file}") from error
        if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"{file} 与资源清单不匹配")
        with ZipFile(io.BytesIO(data)) as pack_zip:
            names = pack_zip.namelist()
            if (pack_zip.testzip() is not None or len(names) < 3
                    or "VERSION" not in names or "ID" not in names
                    or pack_zip.read("VERSION").decode("utf-8") != version
                    or pack_zip.read("ID").decode("utf-8") != pack_id
                    or any(not entry.startswith(pack_id + "/") or entry.endswith("/")
                           for entry in names if entry not in ("VERSION", "ID"))):
                raise ValueError(f"{file} 资源包校验失败")
        files.append((file, data))
        versions.append(version)
    return stage_record(tag, kind, title, manifest_name, manifest_bytes, versions,
                        {"staged": staged, "files": files})


def stage_channel(folder, archive, tag, kind, title):
    if kind == "resources":
        return stage_resources(folder, archive, tag, kind, title)
    return stage_program(folder, archive, tag, kind, title)


def notes(kind):
    if kind == "resources":
        return ("MaaXXL 固定稳定资源更新通道。客户端只读取本标签下的 resources.json 与清单列出的分类资源包；"
                "实际版本以清单中各包的 version 为准。本发布不使用自定义下载地址。")
    return ("MaaXXL 固定稳定程序更新通道。客户端只读取本标签下的 program.json 与 MaaXXL.exe；"
            "实际版本以清单中的 version 为准。本发布不使用自定义下载地址。")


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
            for tag, kind, _, versions, manifest_name, asset_names, _ in staged:
                if kind == "resources":
                    print(f"{tag} {kind} {len(versions)} 个资源包: "
                          + ", ".join(f"{name} v{version}" for name, version in zip(asset_names, versions)))
                else:
                    print(f"{tag} {kind} v{versions[0]}")
            return
        for tag, kind, title, versions, manifest_name, asset_names, paths in staged:
            if release_exists(tag):
                gh("release", "upload", tag, *map(str, paths), "--repo", REPO, "--clobber")
                action = "updated"
            else:
                gh("release", "create", tag, *map(str, paths), "--repo", REPO,
                   "--title", title, "--notes", notes(kind), "--latest=false")
                action = "created"
            if kind == "resources":
                print(f"{action} {tag} {kind} {len(asset_names)} 个资源包 v{versions[0]}")
            else:
                print(f"{action} {tag} {kind} v{versions[0]}")


if __name__ == "__main__":
    main()
