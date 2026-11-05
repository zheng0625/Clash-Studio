use crate::{
    error::{Error, Result},
    util,
};
use rusqlite::{params, types::Value as SqlValue, Connection};
use serde_json::{json, Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
pub struct Store {
    pub directory: PathBuf,
    lock: Mutex<()>,
}
fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut data = Map::new();
    for (i, name) in row.as_ref().column_names().iter().enumerate() {
        let value: SqlValue = row.get(i)?;
        data.insert(
            name.to_string(),
            match value {
                SqlValue::Null => Value::Null,
                SqlValue::Integer(n) => json!(n),
                SqlValue::Real(n) => json!(n),
                SqlValue::Text(s) => json!(s),
                SqlValue::Blob(_) => Value::Null,
            },
        );
    }
    Ok(Value::Object(data))
}
impl Store {
    pub fn new(directory: &Path) -> Result<Self> {
        fs::create_dir_all(directory.join("subscriptions"))?;
        let store = Self {
            directory: directory.into(),
            lock: Mutex::new(()),
        };
        let db = store.connect()?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS subscriptions(id TEXT PRIMARY KEY,title TEXT NOT NULL,source_type TEXT NOT NULL,source_url TEXT NOT NULL DEFAULT '',source TEXT NOT NULL,edits TEXT NOT NULL,published TEXT NOT NULL,token TEXT NOT NULL UNIQUE,revision INTEGER NOT NULL DEFAULT 1,enabled INTEGER NOT NULL DEFAULT 1,interval_minutes INTEGER NOT NULL DEFAULT 0,created_at TEXT NOT NULL,updated_at TEXT NOT NULL,refreshed_at TEXT NOT NULL,last_error TEXT NOT NULL DEFAULT '',source_headers TEXT NOT NULL DEFAULT '{}'); CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT,subscription_id TEXT NOT NULL REFERENCES subscriptions(id) ON DELETE CASCADE,label TEXT NOT NULL,source TEXT NOT NULL,edits TEXT NOT NULL,yaml TEXT NOT NULL,created_at TEXT NOT NULL);")?;
        for item in store.list()? {
            let path = store.yaml_path(item["id"].as_str().unwrap())?;
            if !path.exists() {
                util::atomic(&path, item["published"].as_str().unwrap())?;
            }
        }
        Ok(store)
    }
    fn connect(&self) -> Result<Connection> {
        let db = Connection::open(self.directory.join("studio.sqlite3"))?;
        db.busy_timeout(Duration::from_secs(20))?;
        db.execute_batch("PRAGMA foreign_keys=ON")?;
        Ok(db)
    }
    pub fn yaml_path(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(Error::invalid("订阅文件标识无效"));
        }
        Ok(self
            .directory
            .join("subscriptions")
            .join(format!("{id}.yaml")))
    }
    pub fn get(&self, id: &str) -> Result<Value> {
        let db = self.connect()?;
        let mut q = db.prepare("SELECT * FROM subscriptions WHERE id=?")?;
        q.query_row([id], row).map_err(|e| {
            if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                Error::new(404, "订阅不存在")
            } else {
                e.into()
            }
        })
    }
    pub fn list(&self) -> Result<Vec<Value>> {
        let db = self.connect()?;
        let mut q = db.prepare("SELECT * FROM subscriptions ORDER BY created_at,id")?;
        let rows = q
            .query_map([], row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn token(&self, token: &str) -> Result<Value> {
        let db = self.connect()?;
        db.query_row(
            "SELECT * FROM subscriptions WHERE token=? AND enabled=1",
            [token],
            row,
        )
        .map_err(|_| Error::new(404, "订阅不存在或已停用"))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        &self,
        title: &str,
        kind: &str,
        url: &str,
        source: &str,
        edits: &Value,
        published: &str,
        headers: &Value,
    ) -> Result<String> {
        let _guard = self.lock.lock().unwrap();
        let id = util::key();
        let stamp = util::stamp();
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        tx.execute("INSERT INTO subscriptions(id,title,source_type,source_url,source,edits,published,token,created_at,updated_at,refreshed_at,source_headers) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",params![id,title,kind,url,source,edits.to_string(),published,util::key(),stamp,stamp,stamp,headers.to_string()])?;
        Self::snapshot(&tx, &id, "首次导入")?;
        let path = self.yaml_path(&id)?;
        util::atomic(&path, published)?;
        if let Err(error) = tx.commit() {
            let _ = fs::remove_file(path);
            return Err(error.into());
        }
        Ok(id)
    }
    fn snapshot(db: &Connection, id: &str, label: &str) -> Result<()> {
        db.execute("INSERT INTO history(subscription_id,label,source,edits,yaml,created_at) SELECT id,?,source,edits,published,? FROM subscriptions WHERE id=?",params![label,util::stamp(),id])?;
        db.execute("DELETE FROM history WHERE subscription_id=? AND id NOT IN (SELECT id FROM history WHERE subscription_id=? ORDER BY id DESC LIMIT 50)",params![id,id])?;
        Ok(())
    }
    pub fn update(
        &self,
        id: &str,
        revision: i64,
        values: &Value,
        label: Option<&str>,
    ) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let allowed = [
            "title",
            "source",
            "edits",
            "published",
            "last_error",
            "refreshed_at",
            "enabled",
            "interval_minutes",
            "token",
            "source_headers",
        ];
        let mut values = values
            .as_object()
            .ok_or_else(|| Error::invalid("更新参数无效"))?
            .clone();
        if values.is_empty() || values.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err(Error::invalid("更新参数无效"));
        }
        values.insert("updated_at".into(), json!(util::stamp()));
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let columns = values
            .keys()
            .map(|k| format!("{k}=?"))
            .collect::<Vec<_>>()
            .join(",");
        let mut parameters = values
            .values()
            .map(|v| match v {
                Value::String(s) => SqlValue::Text(s.clone()),
                Value::Bool(b) => SqlValue::Integer(i64::from(*b)),
                Value::Number(n) => SqlValue::Integer(n.as_i64().unwrap_or(0)),
                _ => SqlValue::Null,
            })
            .collect::<Vec<_>>();
        parameters.push(SqlValue::Text(id.into()));
        parameters.push(SqlValue::Integer(revision));
        if tx.execute(
            &format!(
                "UPDATE subscriptions SET {columns},revision=revision+1 WHERE id=? AND revision=?"
            ),
            rusqlite::params_from_iter(parameters),
        )? != 1
        {
            return Err(Error::conflict());
        }
        if let Some(label) = label {
            Self::snapshot(&tx, id, label)?;
        }
        let path = self.yaml_path(id)?;
        let previous = if values.contains_key("published") {
            Some(if path.exists() {
                Some(fs::read(&path)?)
            } else {
                None
            })
        } else {
            None
        };
        if let Some(text) = values.get("published").and_then(Value::as_str) {
            util::atomic(&path, text)?;
        }
        if let Err(error) = tx.commit() {
            if let Some(previous) = previous {
                match previous {
                    Some(bytes) => util::atomic(&path, bytes)?,
                    None => {
                        if path.exists() {
                            fs::remove_file(path)?;
                        }
                    }
                }
            }
            return Err(error.into());
        }
        Ok(())
    }
    pub fn delete(&self, id: &str, revision: i64) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        if tx.execute(
            "DELETE FROM subscriptions WHERE id=? AND revision=?",
            params![id, revision],
        )? != 1
        {
            return Err(Error::conflict());
        }
        let path = self.yaml_path(id)?;
        let old = if path.exists() {
            Some(fs::read(&path)?)
        } else {
            None
        };
        if path.exists() {
            fs::remove_file(&path)?;
        }
        if let Err(error) = tx.commit() {
            if let Some(bytes) = old {
                util::atomic(&path, bytes)?;
            }
            return Err(error.into());
        }
        Ok(())
    }
    pub fn history(&self, id: &str) -> Result<Vec<Value>> {
        self.get(id)?;
        let db = self.connect()?;
        let mut q=db.prepare("SELECT id,label,created_at,length(yaml) AS size FROM history WHERE subscription_id=? ORDER BY id DESC")?;
        let rows = q
            .query_map([id], row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn historical(&self, id: &str, history: i64) -> Result<Value> {
        self.get(id)?;
        let db = self.connect()?;
        db.query_row(
            "SELECT * FROM history WHERE subscription_id=? AND id=?",
            params![id, history],
            row,
        )
        .map_err(|_| Error::new(404, "历史版本不存在"))
    }
}
