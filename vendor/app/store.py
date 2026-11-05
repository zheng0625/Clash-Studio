from __future__ import annotations

import json
import os
import re
import secrets
import sqlite3
import tempfile
import threading
import uuid
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path


def now():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class StaleRevision(Exception):
    pass


class Store:
    def __init__(self, directory: Path):
        directory.mkdir(parents=True, exist_ok=True)
        self.path = directory / "studio.sqlite3"
        self.yaml_directory = directory / 'subscriptions'
        self.yaml_directory.mkdir(parents=True, exist_ok=True)
        self.file_lock = threading.RLock()
        with self.connect() as db:
            db.executescript("""
                PRAGMA journal_mode=WAL;
                CREATE TABLE IF NOT EXISTS subscriptions (
                    id TEXT PRIMARY KEY, title TEXT NOT NULL,
                    source_type TEXT NOT NULL, source_url TEXT NOT NULL DEFAULT '',
                    source TEXT NOT NULL, edits TEXT NOT NULL, published TEXT NOT NULL,
                    token TEXT NOT NULL UNIQUE, revision INTEGER NOT NULL DEFAULT 1,
                    enabled INTEGER NOT NULL DEFAULT 1, interval_minutes INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL, refreshed_at TEXT NOT NULL,
                    last_error TEXT NOT NULL DEFAULT '', source_headers TEXT NOT NULL DEFAULT '{}'
                );
                CREATE TABLE IF NOT EXISTS history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    subscription_id TEXT NOT NULL REFERENCES subscriptions(id) ON DELETE CASCADE,
                    label TEXT NOT NULL, source TEXT NOT NULL, edits TEXT NOT NULL,
                    yaml TEXT NOT NULL, created_at TEXT NOT NULL
                );
            """)
        # Upgrade existing installations without replacing user-edited files.
        with self.file_lock, self.connect() as db:
            for row in db.execute('SELECT id,published FROM subscriptions'):
                path = self.yaml_path(row['id'])
                if not path.exists():
                    self._write_yaml(path, row['published'])

    def yaml_path(self, sub_id):
        if not isinstance(sub_id, str) or not re.fullmatch(r'[A-Za-z0-9_-]{1,128}', sub_id):
            raise ValueError('Invalid subscription file identifier')
        return self.yaml_directory / (sub_id + '.yaml')

    @staticmethod
    def _write_yaml(path, text):
        fd, temporary = tempfile.mkstemp(prefix=path.name + '.', suffix='.tmp', dir=path.parent)
        try:
            with os.fdopen(fd, 'w', encoding='utf-8', newline='') as stream:
                stream.write(text)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, path)
        finally:
            Path(temporary).unlink(missing_ok=True)

    @contextmanager
    def yaml_transaction(self, sub_id):
        # Keep file replacement inside the database transaction; undo it if the
        # SQL commit fails. The lock serializes writes to the same managed files.
        with self.file_lock:
            path, previous, changed = self.yaml_path(sub_id), None, False
            def sync(text):
                nonlocal previous, changed
                previous = path.read_bytes().decode('utf-8') if path.exists() else None
                if text is None:
                    path.unlink(missing_ok=True)
                else:
                    self._write_yaml(path, text)
                changed = True
            try:
                yield sync
            except BaseException:
                if changed:
                    if previous is None:
                        path.unlink(missing_ok=True)
                    else:
                        self._write_yaml(path, previous)
                raise

    @contextmanager
    def connect(self):
        db = sqlite3.connect(self.path, timeout=20)
        db.row_factory = sqlite3.Row
        db.execute("PRAGMA foreign_keys=ON")
        try:
            yield db
            db.commit()
        except Exception:
            db.rollback()
            raise
        finally:
            db.close()

    def get(self, sub_id):
        with self.connect() as db:
            row = db.execute("SELECT * FROM subscriptions WHERE id=?", (sub_id,)).fetchone()
        return dict(row) if row else None

    def list(self):
        with self.connect() as db:
            return [dict(row) for row in db.execute("SELECT * FROM subscriptions ORDER BY created_at,id")]

    def create(self, title, source_type, source_url, source, edits, published, headers):
        sub_id = uuid.uuid4().hex
        stamp = now()
        with self.yaml_transaction(sub_id) as sync, self.connect() as db:
            db.execute("""INSERT INTO subscriptions
                (id,title,source_type,source_url,source,edits,published,token,created_at,updated_at,refreshed_at,source_headers)
                VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
                (sub_id, title, source_type, source_url, source, json.dumps(edits, ensure_ascii=False),
                 published, secrets.token_urlsafe(24), stamp, stamp, stamp, json.dumps(headers)))
            self.snapshot(db, sub_id, "首次导入")
            sync(published)
        return sub_id

    @staticmethod
    def snapshot(db, sub_id, label):
        row = db.execute("SELECT * FROM subscriptions WHERE id=?", (sub_id,)).fetchone()
        db.execute("INSERT INTO history(subscription_id,label,source,edits,yaml,created_at) VALUES(?,?,?,?,?,?)",
                   (sub_id, label, row["source"], row["edits"], row["published"], now()))
        # Keep the newest 50 full snapshots per subscription.
        db.execute("""DELETE FROM history WHERE subscription_id=? AND id NOT IN
                    (SELECT id FROM history WHERE subscription_id=? ORDER BY id DESC LIMIT 50)""", (sub_id, sub_id))

    def update(self, sub_id, revision, values, label=None):
        allowed = {"title", "source", "edits", "published", "last_error", "refreshed_at",
                   "enabled", "interval_minutes", "token", "source_headers"}
        if not values or not set(values) <= allowed:
            raise ValueError("Invalid update")
        values = {**values, "updated_at": now()}
        with self.yaml_transaction(sub_id) as sync, self.connect() as db:
            statement = ",".join(f"{key}=?" for key in values)
            result = db.execute(f"UPDATE subscriptions SET {statement},revision=revision+1 WHERE id=? AND revision=?",
                                (*values.values(), sub_id, revision))
            if result.rowcount != 1:
                raise StaleRevision()
            if label:
                self.snapshot(db, sub_id, label)
            if 'published' in values:
                sync(values['published'])

    def history(self, sub_id):
        with self.connect() as db:
            return [dict(row) for row in db.execute(
                "SELECT id,label,created_at,length(yaml) AS size FROM history WHERE subscription_id=? ORDER BY id DESC", (sub_id,))]

    def historical(self, sub_id, history_id):
        with self.connect() as db:
            row = db.execute("SELECT * FROM history WHERE subscription_id=? AND id=?", (sub_id, history_id)).fetchone()
            return dict(row) if row else None

    def by_token(self, token):
        with self.connect() as db:
            row = db.execute("SELECT * FROM subscriptions WHERE token=? AND enabled=1", (token,)).fetchone()
            return dict(row) if row else None

    def delete(self, sub_id, revision):
        with self.yaml_transaction(sub_id) as sync, self.connect() as db:
            result = db.execute("DELETE FROM subscriptions WHERE id=? AND revision=?", (sub_id, revision))
            if result.rowcount != 1:
                raise StaleRevision()
            sync(None)
