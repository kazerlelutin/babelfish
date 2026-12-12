#!/usr/bin/env python3
"""Offline, credential-free Babelfish backup and restore (stdlib only)."""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import sqlite3
import tempfile
import zipfile

TABLES = {
    "attempts": "ts INTEGER,pack TEXT,card TEXT,lang TEXT,points INTEGER,assistance INTEGER,mistakes INTEGER",
    "mastery": "pack TEXT,card TEXT,lang TEXT,level INTEGER NOT NULL,due INTEGER NOT NULL,PRIMARY KEY(pack,card,lang)",
    "concept_mastery": "concept TEXT,lang TEXT,skill TEXT,level INTEGER NOT NULL,due INTEGER NOT NULL,PRIMARY KEY(concept,lang,skill)",
    "media_metadata": "path TEXT PRIMARY KEY,description TEXT NOT NULL,concept TEXT NOT NULL,tags TEXT NOT NULL,author TEXT NOT NULL,source TEXT NOT NULL,license TEXT NOT NULL",
    "completed_days": "ts INTEGER NOT NULL",
    "learning_sessions": "pack TEXT,lang TEXT,queue TEXT NOT NULL,cursor INTEGER NOT NULL,PRIMARY KEY(pack,lang)",
    "offline_receipts": "id TEXT PRIMARY KEY, payload_hash TEXT NOT NULL, points INTEGER NOT NULL",
    "daily_goals": "lang TEXT PRIMARY KEY,target INTEGER NOT NULL CHECK(target BETWEEN 1 AND 100)",
}
LIMIT = 2 * 1024**3
MAX_FILES = 20000

def columns(db, table):
    return [r[1] for r in db.execute(f"PRAGMA table_info({table})")]

def schema(db):
    for table, definition in TABLES.items():
        db.execute(f"CREATE TABLE {table} ({definition})")

def safe_name(name):
    p = PurePosixPath(name)
    if (p.is_absolute() or "\\" in name or "\x00" in name
            or any(x in ("", ".", "..") for x in name.split("/"))):
        raise ValueError(f"Unsafe archive path: {name}")
    if name != "progress.json" and not name.startswith("packs/"):
        raise ValueError(f"Unexpected archive path: {name}")
    return p

def checksum(data):
    return hashlib.sha256(data).hexdigest()

def export(root, archive):
    root, archive = Path(root), Path(archive)
    if archive.exists():
        raise ValueError("Archive already exists")
    if not (root / "packs").is_dir():
        raise ValueError("Missing packs directory")
    if archive.resolve().is_relative_to((root / "packs").resolve()):
        raise ValueError("Archive must be outside packs")
    with sqlite3.connect((root / "babelfish.sqlite").resolve().as_uri() + "?mode=ro", uri=True) as db:
        db.execute("BEGIN")
        progress = {}
        for table in TABLES:
            if not columns(db, table):
                continue
            progress[table] = {"columns": columns(db, table), "rows": db.execute(f"SELECT * FROM {table}").fetchall()}
    manifest = {"version": 1, "files": {}}
    created = False
    try:
        with archive.open("xb") as stream:
            created = True
            os.chmod(archive, 0o600)
            with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as z:
                total = 0
                def add(name, data):
                    nonlocal total
                    safe_name(name)
                    total += len(data)
                    if total > LIMIT or len(manifest["files"]) >= MAX_FILES:
                        raise ValueError("Backup size limit exceeded")
                    manifest["files"][name] = {"sha256": checksum(data), "size": len(data)}
                    z.writestr(name, data)
                add("progress.json", json.dumps(progress, ensure_ascii=False).encode())
                for p in sorted((root / "packs").rglob("*")):
                    if p.is_symlink():
                        raise ValueError(f"Symlink not supported: {p}")
                    if p.is_file():
                        if p.stat().st_size > LIMIT - total:
                            raise ValueError("Backup size limit exceeded")
                        add(p.relative_to(root).as_posix(), p.read_bytes())
                z.writestr("manifest.json", json.dumps(manifest, ensure_ascii=False))
    except BaseException:
        if created:
            archive.unlink(missing_ok=True)
        raise
    return manifest

def validate(archive, stage):
    with zipfile.ZipFile(archive) as z:
        infos = z.infolist()
        names = [i.filename for i in infos]
        if len(names) != len(set(names)) or len(names) > MAX_FILES + 1:
            raise ValueError("Duplicate or too many archive entries")
        if sum(i.file_size for i in infos) > LIMIT + 8*1024**2:
            raise ValueError("Archive too large")
        if "manifest.json" not in names or z.getinfo("manifest.json").file_size > 8*1024**2:
            raise ValueError("Missing or oversized manifest")
        manifest = json.loads(z.read("manifest.json"))
        if manifest.get("version") != 1 or not isinstance(manifest.get("files"), dict):
            raise ValueError("Unsupported backup version")
        files = manifest["files"]
        if set(names) != set(files) | {"manifest.json"} or "progress.json" not in files:
            raise ValueError("Archive and manifest disagree")
        for name, metadata in files.items():
            safe_name(name)
            info = z.getinfo(name)
            if info.is_dir() or info.file_size != metadata["size"]:
                raise ValueError(f"Invalid size or entry: {name}")
            dest = stage / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            digest = hashlib.sha256()
            with z.open(info) as src, dest.open("xb") as out:
                while chunk := src.read(1024*1024):
                    digest.update(chunk)
                    out.write(chunk)
            if digest.hexdigest() != metadata["sha256"]:
                raise ValueError(f"Checksum mismatch: {name}")
    progress = json.loads((stage / "progress.json").read_text())
    if not isinstance(progress, dict) or set(progress) - set(TABLES):
        raise ValueError("Unexpected progress tables")
    with sqlite3.connect(stage / "babelfish.sqlite") as db:
        schema(db)
        for table, data in progress.items():
            cols = columns(db, table)
            if data["columns"] != cols:
                raise ValueError(f"Incompatible columns in {table}")
            if not isinstance(data["rows"], list) or any(not isinstance(row, list) or len(row) != len(cols) for row in data["rows"]):
                raise ValueError(f"Invalid rows in {table}")
            db.executemany(f"INSERT INTO {table} VALUES ({','.join('?' for _ in cols)})", data["rows"])
        if db.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
            raise ValueError("SQLite integrity check failed")
    (stage / "packs").mkdir(exist_ok=True)
    return manifest

def restore(root, archive, check_only=False):
    root = Path(root)
    if check_only:
        with tempfile.TemporaryDirectory() as tmp:
            return validate(archive, Path(tmp))
    if root.is_symlink():
        raise ValueError("Target may not be a symlink")
    root.mkdir(parents=True, exist_ok=True)
    if any(root.iterdir()):
        raise ValueError("Restore requires an empty data directory; existing data is not overwritten")
    with tempfile.TemporaryDirectory(prefix=".restore-", dir=root) as tmp:
        stage = Path(tmp)
        manifest = validate(archive, stage)
        if any(p != stage for p in root.iterdir()):
            raise ValueError("Target changed during restore")
        installed = []
        try:
            for name in ("packs", "babelfish.sqlite"):
                dest = root / name
                if dest.exists():
                    raise ValueError("Target changed during restore")
                (stage / name).rename(dest)
                installed.append(dest)
        except BaseException:
            for p in reversed(installed):
                p.rename(stage / p.name)
            raise
        return manifest

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["export", "check", "restore"])
    parser.add_argument("archive")
    parser.add_argument("--data", default="/data")
    args = parser.parse_args()
    try:
        result = export(args.data, args.archive) if args.command == "export" else restore(args.data, args.archive, args.command == "check")
        print(f"{args.command}: OK ({len(result['files'])} files)")
    except (OSError, ValueError, KeyError, TypeError, sqlite3.Error, zipfile.BadZipFile) as exc:
        parser.exit(1, f"Backup error: {exc}\n")

if __name__ == "__main__":
    main()
