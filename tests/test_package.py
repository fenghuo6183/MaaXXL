import hashlib
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from zipfile import ZipFile

from tools.package import save_package


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.project = Path(temp.name)
        self.output = self.project / "完成"
        self.exe = self.project / "maa-xxl.exe"
        self.exe.write_bytes(b"MZ-test-fixture")

    def save(self, number):
        return save_package(self.project, self.exe, str(number) * 40)

    def test_fourth_save_replaces_only_the_first_package(self):
        first, second, third = [self.save(i) for i in range(1, 4)]
        self.assertEqual(set(self.output.iterdir()), {first, second, third})
        fourth = self.save(4)
        self.assertEqual(set(self.output.iterdir()), {second, third, fourth})
        with ZipFile(fourth) as archive:
            self.assertIsNone(archive.testzip())
            self.assertEqual(set(archive.namelist()), {"MaaXXL.exe", "README.md", "LICENSE", "NOTICE"})
            self.assertEqual(archive.read("MaaXXL.exe"), self.exe.read_bytes())
            notes = archive.read("README.md").decode("utf-8")
            self.assertIn("4" * 40, notes)
            self.assertIn(hashlib.sha256(self.exe.read_bytes()).hexdigest(), notes)

    def test_excludes_user_files_and_sorts_by_save_order_not_modification_time(self):
        first, second, third = [self.save(i) for i in range(1, 4)]
        os.utime(second, (1, 1))
        manual = self.output / "MaaXXL-000000-20000101-000000-aaaaaaaaaaaa.zip"
        shutil.copyfile(first, manual)
        unrelated = self.output / "笔记.txt"
        unrelated.write_bytes(b"keep")
        folder = self.output / "MaaXXL-20000102-000000-000000-bbbbbbbbbbbb.zip"
        folder.mkdir()
        fourth = self.save(4)
        self.assertEqual(set(self.output.iterdir()), {second, third, fourth, manual, unrelated, folder})
        self.assertEqual(unrelated.read_bytes(), b"keep")

    def test_empty_build_leaves_all_three_packages_intact(self):
        versions = {self.save(i) for i in range(1, 4)}
        self.exe.write_bytes(b"")
        with self.assertRaises(ValueError):
            self.save(4)
        self.assertEqual(set(self.output.iterdir()), versions)

    def test_concurrent_saves_share_one_queue(self):
        versions = [self.save(i) for i in range(1, 4)]
        with ThreadPoolExecutor(max_workers=2) as writers:
            added = list(writers.map(self.save, (4, 5)))
        self.assertEqual(set(self.output.iterdir()), {versions[-1], *added})

    def test_refuses_a_redirected_output_directory(self):
        elsewhere = self.project / "other"
        elsewhere.mkdir()
        if os.name == "nt":
            subprocess.run(
                ["cmd", "/c", "mklink", "/J", str(self.output), str(elsewhere)],
                check=True, capture_output=True,
            )
        else:
            self.output.symlink_to(elsewhere, target_is_directory=True)
        with self.assertRaises(ValueError):
            self.save(1)
        self.assertEqual(list(elsewhere.iterdir()), [])
