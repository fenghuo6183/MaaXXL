import hashlib
import io
import json
from contextlib import redirect_stdout
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from tools import publish_github


def make_pack(pack_id, version, payload=b"test-template"):
    stream = io.BytesIO()
    with ZipFile(stream, "w") as archive:
        archive.writestr("VERSION", version)
        archive.writestr("ID", pack_id)
        archive.writestr(f"{pack_id}/title.png", payload)
    return stream.getvalue()


class PublishTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.project = Path(temp.name)
        self.package = self.project / "MaaXXL-000001-20270102-000000-aaaaaaaaaaaa.zip"
        exe = b"MZ-test-fixture"
        program = dict(kind="program", version="1.0.0", size=len(exe),
                       sha256=hashlib.sha256(exe).hexdigest())
        entries = []
        packs = []
        for pack_id, name, version in (("guild", "公会模板", "1.0.0"), ("help", "帮助模板", "1.0.1")):
            data = make_pack(pack_id, version)
            filename = f"MaaXXL-resources-{pack_id}.zip"
            packs.append((filename, data))
            entries.append(dict(id=pack_id, name=name, version=version, file=filename,
                                size=len(data), sha256=hashlib.sha256(data).hexdigest()))
        resources = dict(kind="resources", packs=entries)
        with ZipFile(self.package, "w") as archive:
            archive.writestr("MaaXXL.exe", exe)
            archive.writestr("program.json", json.dumps(program))
            archive.writestr("resource/resources.json", json.dumps(resources))
            for filename, data in packs:
                archive.writestr("resource/" + filename, data)

    def test_dry_run_validates_and_prints_every_channel_without_touching_github(self):
        output = io.StringIO()
        with patch.object(publish_github, "project_root", return_value=self.project), \
                patch.object(publish_github, "gh", side_effect=AssertionError("must not call gh")), \
                patch.object(publish_github, "release_exists", side_effect=AssertionError("must not query GitHub")), \
                patch("sys.argv", ["publish_github.py", str(self.package), "--dry-run"]), \
                redirect_stdout(output):
            publish_github.main()
        text = output.getvalue()
        self.assertIn("program-stable program v1.0.0", text)
        self.assertIn("resources-stable resources 2 个资源包", text)
        self.assertIn("MaaXXL-resources-guild.zip v1.0.0", text)
        self.assertIn("MaaXXL-resources-help.zip v1.0.1", text)

    def test_creates_or_updates_fixed_tags_with_manifests_and_pack_assets(self):
        for exists, expected in ((False, "create"), (True, "upload")):
            with self.subTest(exists=exists):
                calls = []
                with patch.object(publish_github, "project_root", return_value=self.project), \
                        patch.object(publish_github, "gh", side_effect=lambda *args: calls.append(args) or ""), \
                        patch.object(publish_github, "release_exists", return_value=exists), \
                        patch("sys.argv", ["publish_github.py", str(self.package)]), \
                        redirect_stdout(io.StringIO()):
                    publish_github.main()
                self.assertEqual(len(calls), 2)
                self.assertEqual(calls[0][0], "release")
                self.assertEqual(calls[1][0], "release")
                if exists:
                    self.assertEqual(calls[0][1], "upload")
                    self.assertEqual(calls[0][2], "program-stable")
                    self.assertIn("--clobber", calls[0])
                    self.assertEqual(calls[1][2], "resources-stable")
                    self.assertIn("--repo", calls[1])
                    self.assertEqual(calls[1][calls[1].index("--repo") + 1], "fenghuo6183/MaaXXL")
                else:
                    self.assertEqual(calls[0][1], "create")
                    self.assertEqual(calls[0][2], "program-stable")
                    self.assertEqual(calls[1][1], "create")
                    self.assertEqual(calls[1][2], "resources-stable")
                    self.assertIn("--latest=false", calls[0])
                    self.assertIn("--latest=false", calls[1])
                for call in calls:
                    names = {Path(str(arg)).name for arg in call
                             if str(arg).endswith((".json", ".zip", ".exe"))}
                    if call[2] == "resources-stable":
                        self.assertEqual(names, {
                            "resources.json",
                            "MaaXXL-resources-guild.zip",
                            "MaaXXL-resources-help.zip",
                        })
                    else:
                        self.assertEqual(names, {"program.json", "MaaXXL.exe"})

    def test_refuses_delivery_missing_or_mismatching_a_listed_pack(self):
        with ZipFile(self.package) as source:
            files = {name: source.read(name) for name in source.namelist()}
        files.pop("resource/MaaXXL-resources-help.zip")
        broken = self.project / "broken.zip"
        with ZipFile(broken, "w") as archive:
            for name, data in files.items():
                archive.writestr(name, data)
        with ZipFile(broken) as archive, tempfile.TemporaryDirectory() as folder:
            with self.assertRaises(ValueError):
                publish_github.stage_channel(
                    Path(folder), archive, "resources-stable", "resources", "MaaXXL 资源稳定版")


if __name__ == "__main__":
    unittest.main()