//! Optional Turso/LibSQL snapshot persistence (specs/04 §3).
//!
//! Two store backends behind one enum:
//! - `File` — local LibSQL/SQLite file URL (`file:...`) via rusqlite (bundled);
//! - `Http` — remote Turso over HTTPS using the v2 pipeline HTTP API.
//!
//! The engine is authoritative in memory; snapshots are named, immutable
//! exports used for save/load only. No database server exists in this system.

use std::sync::Mutex;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::error::AppError;

/// One restored/serialized cache row (specs/01 §1.4 DDL shape).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRow {
    pub key: String,
    pub value_json: String,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotSource {
    Manual,
    Auto,
    Shutdown,
}

impl SnapshotSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            SnapshotSource::Manual => "manual",
            SnapshotSource::Auto => "auto",
            SnapshotSource::Shutdown => "shutdown",
        }
    }
}

pub enum Store {
    File(Mutex<Connection>),
    Http(TursoClient),
}

pub struct SnapshotHandle {
    pub store: Store,
}

impl SnapshotHandle {
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("TURSO_DATABASE_URL").ok().filter(|u| !u.is_empty())?;
        Self::from_url_with_token(&url, std::env::var("TURSO_AUTH_TOKEN").ok())
    }

    pub fn from_url(url: &str) -> Option<Self> {
        Self::from_url_with_token(url, None)
    }

    fn from_url_with_token(url: &str, token: Option<String>) -> Option<Self> {
        let url = url.to_string();
        if url.starts_with("file:") || url.starts_with("libsql:") && !url.contains("://") {
            let path = url
                .strip_prefix("libsql:")
                .or_else(|| url.strip_prefix("file:"))
                .unwrap_or(&url);
            let conn = Connection::open(path)
                .map_err(|e| format!("snapshot store open failed: {e}"))
                .ok()?;
            Some(Self { store: Store::File(Mutex::new(conn)) })
        } else {
            Some(Self { store: Store::Http(TursoClient::new(url, token)) })
        }
    }

    #[allow(dead_code)]
    fn _unused(_token: Option<String>) {}

    /// Idempotent DDL (specs/01 §1.4).
    fn init_schema(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv_persist (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                snapshot_name TEXT NOT NULL,
                key TEXT NOT NULL,
                value_json TEXT NOT NULL,
                expires_at INTEGER,
                created_at INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL,
                saved_at INTEGER NOT NULL
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_kv_persist_name_key ON kv_persist (snapshot_name, key);
            CREATE INDEX IF NOT EXISTS idx_kv_persist_name_saved ON kv_persist (snapshot_name, saved_at);
            CREATE INDEX IF NOT EXISTS idx_kv_persist_expires ON kv_persist (snapshot_name, expires_at);
            CREATE TABLE IF NOT EXISTS snapshots (
                snapshot_name TEXT PRIMARY KEY,
                entry_count INTEGER NOT NULL,
                total_bytes INTEGER NOT NULL,
                source TEXT NOT NULL DEFAULT 'manual',
                engine_uptime INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );",
        )
        .map_err(|e| AppError::PersistenceError(format!("DDL failed: {e}")))
    }

    pub async fn save(
        &self,
        name: &str,
        source: SnapshotSource,
        uptime_ms: u64,
        rows: &[SnapshotRow],
        now_ms: i64,
    ) -> Result<(), AppError> {
        let total_bytes: u64 = rows.iter().map(|r| r.size_bytes).sum();
        match &self.store {
            Store::File(conn) => {
                let conn = conn.lock().unwrap();
                Self::init_schema(&conn)?;
                // A row in `snapshots` is only committed after all kv_persist rows succeed.
                let tx = conn.unchecked_transaction().map_err(|e| AppError::PersistenceError(e.to_string()))?;
                let exists: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM snapshots WHERE snapshot_name = ?1",
                        [name],
                        |r| r.get(0),
                    )
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                if exists > 0 {
                    return Err(AppError::Conflict {
                        message: format!("snapshot {name} already exists"),
                        details: JsonValue::Null,
                    });
                }
                for r in rows {
                    tx.execute(
                        "INSERT INTO kv_persist (snapshot_name, key, value_json, expires_at, created_at, size_bytes, saved_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        rusqlite::params![name, r.key, r.value_json, r.expires_at, r.created_at, r.size_bytes as i64, now_ms],
                    )
                    .map_err(|e| AppError::PersistenceError(format!("row insert failed: {e}")))?;
                }
                tx.execute(
                    "INSERT INTO snapshots (snapshot_name, entry_count, total_bytes, source, engine_uptime, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    rusqlite::params![name, rows.len() as i64, total_bytes as i64, source.as_str(), uptime_ms as i64, now_ms],
                )
                .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                tx.commit().map_err(|e| AppError::PersistenceError(e.to_string()))?;
                Ok(())
            }
            Store::Http(client) => {
                client.save(name, source, uptime_ms, rows, total_bytes, now_ms).await
            }
        }
    }

    pub async fn load(&self, name: &str) -> Result<Vec<SnapshotRow>, AppError> {
        match &self.store {
            Store::File(conn) => {
                let conn = conn.lock().unwrap();
                Self::init_schema(&conn)?;
                let mut stmt = conn
                    .prepare(
                        "SELECT key, value_json, expires_at, created_at, size_bytes
                         FROM kv_persist WHERE snapshot_name = ?1 ORDER BY id",
                    )
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                let rows = stmt
                    .query_map([name], |r| {
                        Ok(SnapshotRow {
                            key: r.get(0)?,
                            value_json: r.get(1)?,
                            expires_at: r.get(2)?,
                            created_at: r.get(3)?,
                            size_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                        })
                    })
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                Ok(rows)
            }
            Store::Http(client) => client.load(name).await,
        }
    }

    pub async fn list(&self) -> Result<Vec<crate::dto::SnapshotSummary>, AppError> {
        match &self.store {
            Store::File(conn) => {
                let conn = conn.lock().unwrap();
                Self::init_schema(&conn)?;
                let mut stmt = conn
                    .prepare("SELECT snapshot_name, entry_count, total_bytes, source, created_at FROM snapshots ORDER BY created_at DESC")
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(crate::dto::SnapshotSummary {
                            snapshot_name: r.get(0)?,
                            entry_count: r.get::<_, i64>(1)?.max(0) as u64,
                            total_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                            source: r.get(3)?,
                            created_at: r.get(4)?,
                        })
                    })
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::PersistenceError(e.to_string()))?;
                Ok(rows)
            }
            Store::Http(client) => client.list().await,
        }
    }

    /// Newest snapshot by created_at (for default load).
    pub async fn latest_name(&self) -> Result<Option<String>, AppError> {
        let all = self.list().await?;
        Ok(all.into_iter().next().map(|s| s.snapshot_name))
    }
}

/// Turso v2 pipeline HTTP client (JSON, rustls).
pub struct TursoClient {
    url: String,
    token: Option<String>,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct PipelineResponse {
    results: Vec<PipelineResult>,
}

#[derive(Deserialize)]
struct PipelineResult {
    #[serde(rename = "type")]
    #[allow(dead_code)]
    kind: String,
    #[serde(default)]
    response: Option<PipelineResponse2>,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct PipelineResponse2 {
    #[serde(default)]
    result: Option<QueryResult>,
}

#[derive(Deserialize)]
struct QueryResult {
    #[serde(default)]
    rows: Vec<Vec<Cell>>,
}

#[derive(Deserialize)]
struct Cell {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

impl Cell {
    fn as_i64(&self) -> Option<i64> {
        match self.kind.as_str() {
            "integer" | "float" => self.value.parse().ok(),
            _ => None,
        }
    }
    fn as_text(&self) -> Option<String> {
        match self.kind.as_str() {
            "null" => None,
            _ => Some(self.value.clone()),
        }
    }
}

impl TursoClient {
    pub fn new(url: String, token: Option<String>) -> Self {
        Self {
            url: url.trim_end_matches('/').to_string(),
            token,
            http: reqwest::Client::new(),
        }
    }

    async fn pipeline(
        &self,
        stmts: Vec<(String, Vec<serde_json::Value>)>,
    ) -> Result<PipelineResponse, AppError> {
        let requests: Vec<serde_json::Value> = stmts
            .into_iter()
            .map(|(sql, args)| {
                serde_json::json!({
                    "type": "execute",
                    "stmt": { "sql": sql, "args": args }
                })
            })
            .chain(std::iter::once(serde_json::json!({"type": "close"})))
            .collect();
        let mut req = self
            .http
            .post(format!("{}/v2/pipeline", self.url))
            .json(&serde_json::json!({ "requests": requests }));
        if let Some(tok) = &self.token {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AppError::PersistenceError(format!("turso unreachable: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::PersistenceError(format!(
                "turso returned HTTP {}",
                resp.status()
            )));
        }
        resp.json::<PipelineResponse>()
            .await
            .map_err(|e| AppError::PersistenceError(format!("turso bad response: {e}")))
    }

    fn check_errors(resp: &PipelineResponse) -> Result<(), AppError> {
        for r in &resp.results {
            if let Some(err) = &r.error {
                let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("unknown");
                // duplicate snapshot name → immutable names → 409 conflict
                if msg.to_lowercase().contains("unique") || msg.to_lowercase().contains("constraint") {
                    return Err(AppError::Conflict {
                        message: "snapshot name already exists".into(),
                        details: JsonValue::Null,
                    });
                }
                return Err(AppError::PersistenceError(msg.to_string()));
            }
        }
        Ok(())
    }

    pub async fn save(
        &self,
        name: &str,
        source: SnapshotSource,
        uptime_ms: u64,
        rows: &[SnapshotRow],
        total_bytes: u64,
        now_ms: i64,
    ) -> Result<(), AppError> {
        let mut stmts: Vec<(String, Vec<serde_json::Value>)> = vec![(
            "CREATE TABLE IF NOT EXISTS kv_persist (id INTEGER PRIMARY KEY AUTOINCREMENT, snapshot_name TEXT NOT NULL, key TEXT NOT NULL, value_json TEXT NOT NULL, expires_at INTEGER, created_at INTEGER NOT NULL, size_bytes INTEGER NOT NULL, saved_at INTEGER NOT NULL);
             CREATE UNIQUE INDEX IF NOT EXISTS idx_kv_persist_name_key ON kv_persist (snapshot_name, key);
             CREATE TABLE IF NOT EXISTS snapshots (snapshot_name TEXT PRIMARY KEY, entry_count INTEGER NOT NULL, total_bytes INTEGER NOT NULL, source TEXT NOT NULL DEFAULT 'manual', engine_uptime INTEGER NOT NULL, created_at INTEGER NOT NULL);".to_string(),
            vec![],
        )];
        for r in rows {
            stmts.push((
                "INSERT INTO kv_persist (snapshot_name, key, value_json, expires_at, created_at, size_bytes, saved_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)".to_string(),
                vec![
                    serde_json::json!({"type":"text","value": name}),
                    serde_json::json!({"type":"text","value": r.key}),
                    serde_json::json!({"type":"text","value": r.value_json}),
                    match r.expires_at {
                        Some(e) => serde_json::json!({"type":"integer","value": e.to_string()}),
                        None => serde_json::json!({"type":"null","value":""}),
                    },
                    serde_json::json!({"type":"integer","value": r.created_at.to_string()}),
                    serde_json::json!({"type":"integer","value": (r.size_bytes as i64).to_string()}),
                    serde_json::json!({"type":"integer","value": now_ms.to_string()}),
                ],
            ));
        }
        stmts.push((
            "INSERT INTO snapshots (snapshot_name, entry_count, total_bytes, source, engine_uptime, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)".to_string(),
            vec![
                serde_json::json!({"type":"text","value": name}),
                serde_json::json!({"type":"integer","value": (rows.len() as i64).to_string()}),
                serde_json::json!({"type":"integer","value": (total_bytes as i64).to_string()}),
                serde_json::json!({"type":"text","value": source.as_str()}),
                serde_json::json!({"type":"integer","value": (uptime_ms as i64).to_string()}),
                serde_json::json!({"type":"integer","value": now_ms.to_string()}),
            ],
        ));
        let resp = self.pipeline(stmts).await?;
        Self::check_errors(&resp)
    }

    pub async fn load(&self, name: &str) -> Result<Vec<SnapshotRow>, AppError> {
        let resp = self.pipeline(vec![(format!(
            "SELECT key, value_json, expires_at, created_at, size_bytes FROM kv_persist WHERE snapshot_name = '{name}' ORDER BY id"
        ), vec![])]).await?;
        Self::check_errors(&resp)?;
        for r in &resp.results {
            if let Some(resp2) = &r.response {
                if let Some(qr) = &resp2.result {
                    return Ok(qr
                        .rows
                        .iter()
                        .map(|row| SnapshotRow {
                            key: row[0].as_text().unwrap_or_default(),
                            value_json: row[1].as_text().unwrap_or_default(),
                            expires_at: row[2].as_i64(),
                            created_at: row[3].as_i64().unwrap_or(0),
                            size_bytes: row[4].as_i64().unwrap_or(0).max(0) as u64,
                        })
                        .collect());
                }
            }
        }
        Ok(vec![])
    }

    pub async fn list(&self) -> Result<Vec<crate::dto::SnapshotSummary>, AppError> {
        let resp = self.pipeline(vec![(
            "SELECT snapshot_name, entry_count, total_bytes, source, created_at FROM snapshots ORDER BY created_at DESC".to_string(),
            vec![],
        )])
        .await?;
        Self::check_errors(&resp)?;
        for r in &resp.results {
            if let Some(resp2) = &r.response {
                if let Some(qr) = &resp2.result {
                    return Ok(qr
                        .rows
                        .iter()
                        .map(|row| crate::dto::SnapshotSummary {
                            snapshot_name: row[0].as_text().unwrap_or_default(),
                            entry_count: row[1].as_i64().unwrap_or(0).max(0) as u64,
                            total_bytes: row[2].as_i64().unwrap_or(0).max(0) as u64,
                            source: row[3].as_text().unwrap_or_else(|| "manual".into()),
                            created_at: row[4].as_i64().unwrap_or(0),
                        })
                        .collect());
                }
            }
        }
        Ok(vec![])
    }
}
