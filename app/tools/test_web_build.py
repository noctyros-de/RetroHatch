# SPDX-License-Identifier: GPL-3.0-only
# SPDX-FileCopyrightText: 2026 Noctyros
"""Static web packaging must reject private data, stale source and invalid WASM."""
import tempfile,unittest
from pathlib import Path
from package_release import ROOT,web_files,web_release_name
class WebPackageTests(unittest.TestCase):
    def fixture(self,root):
        files={"index.html":(ROOT/"app/web/index.html").read_bytes(),
               "pkg/retrohatch.js":b"synthetic generated glue",
               "pkg/retrohatch_bg.wasm":b"\0asm\x01\0\0\0",
               "pkg/snippets/test/web/platform.js":(ROOT/"app/web/platform.js").read_bytes()}
        for name in ("LICENSE","COPYRIGHT.md","THIRD_PARTY_NOTICES.md","THIRD_PARTY_LICENSES.md","SOURCE.md","DEPLOYMENT.md","LICENSES/WASM_CARGO_PACKAGES.json","LICENSES/WASM_CARGO_NOTICES.txt","app/LICENSES/BrickEmuPy-CC0-1.0.txt"):
            files[name]=b"synthetic notice"
        for name,data in files.items():
            p=root/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(data)
        return files
    def test_exact_browser_sources_and_wasm_are_required(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp);files=self.fixture(root)
            self.assertEqual(set(web_files(root)),set(files))
            (root/"index.html").write_text("stale source")
            with self.assertRaisesRegex(ValueError,"candidate source"):web_files(root)
    def test_crlf_checkout_preserves_source_comparison_without_accepting_edits(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp);self.fixture(root)
            for name in ("index.html","pkg/snippets/test/web/platform.js"):
                p=root/name;p.write_bytes(p.read_bytes().replace(b"\r\n",b"\n").replace(b"\n",b"\r\n"))
            web_files(root)
            (root/"pkg/snippets/test/web/platform.js").write_bytes(b"changed adapter")
            with self.assertRaisesRegex(ValueError,"candidate source"):web_files(root)

    def test_private_artifacts_and_invalid_wasm_are_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp);self.fixture(root)
            (root/"private.rom").write_bytes(b"synthetic forbidden data")
            with self.assertRaisesRegex(ValueError,"Unexpected"):web_files(root)
            (root/"private.rom").unlink()
            (root/"pkg/retrohatch_bg.wasm").write_bytes(b"not WebAssembly")
            with self.assertRaisesRegex(ValueError,"Invalid WebAssembly"):web_files(root)
    def test_web_archive_version_is_validated(self):
        self.assertEqual(web_release_name("0.14.0"),"RetroHatch-v0.14.0-Web.zip")
        with self.assertRaises(ValueError):web_release_name("../private")
if __name__=="__main__":unittest.main()
