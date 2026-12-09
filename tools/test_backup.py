import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
import zipfile

from backup import export, restore, schema

class BackupTests(unittest.TestCase):
    def test_roundtrip_and_no_overwrite(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "source"
            (source / "packs" / "assets").mkdir(parents=True)
            (source / "packs" / "sample.babel").write_text("@babel 1\n@id sample\n[water]\nkind: production\ncontext: 💧\nko: 물\n")
            (source / "packs" / "assets" / "sample.png").write_bytes(b"test media")
            with sqlite3.connect(source / "babelfish.sqlite") as db:
                schema(db)
                db.execute("INSERT INTO attempts VALUES(1,'sample','water','ko',10,0,0)")
                db.execute("INSERT INTO daily_goals VALUES('ko',6)")
                db.execute("CREATE TABLE sessions(token TEXT)")
                db.execute("INSERT INTO sessions VALUES('private-token')")
                db.execute("CREATE TABLE auth_state(step INTEGER)")
            archive = root / "backup.zip"
            export(source, archive)
            with zipfile.ZipFile(archive) as z:
                self.assertNotIn(b"private-token", z.read("progress.json"))
                self.assertNotIn("sessions", json.loads(z.read("progress.json")))
            dest = root / "destination"
            restore(dest, archive, True)
            self.assertFalse(dest.exists())
            restore(dest, archive)
            with sqlite3.connect(dest / "babelfish.sqlite") as db:
                self.assertEqual(db.execute("SELECT points FROM attempts").fetchone(), (10,))
                self.assertEqual(db.execute("SELECT target FROM daily_goals").fetchone(), (6,))
                self.assertIsNone(db.execute("SELECT name FROM sqlite_master WHERE name='sessions'").fetchone())
            self.assertEqual((dest / "packs" / "assets" / "sample.png").read_bytes(), b"test media")
            with self.assertRaises(ValueError):
                restore(dest, archive)
            with self.assertRaises(ValueError):
                export(source, archive)

    def test_reject_unsafe_and_corrupted_archives(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("../escape", "packs/sample.babel"):
                archive = root / "bad.zip"
                with zipfile.ZipFile(archive, "w") as z:
                    z.writestr(name, b"bad")
                    z.writestr("progress.json", b"{}")
                    z.writestr("manifest.json", json.dumps({"version":1,"files":{
                        name:{"size":3,"sha256":"wrong"},
                        "progress.json":{"size":2,"sha256":"wrong"}
                    }}))
                dest = root / "destination"
                with self.assertRaises(ValueError):
                    restore(dest, archive)
                self.assertEqual(list(dest.iterdir()), [])
                self.assertFalse((root / "escape").exists())

if __name__ == "__main__":
    unittest.main()
