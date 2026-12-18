//! Local SQLite persistence: watchlist, settings, candle cache, analyses, LLM usage ledger.

use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use vni_copilot_core::{CoreError, OhlcvBar};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchlistItem {
    pub symbol: String,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub sort_order: i64,
    pub added_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisRecord {
    pub id: String,
    pub symbol: String,
    /// "analysis" (structured report) or "chat" (conversation summary).
    pub kind: String,
    pub model: String,
    pub result_json: serde_json::Value,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: f64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    pub model: String,
    pub purpose: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub cost_usd: f64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub cost_usd: f64,
    pub requests: i64,
}

fn db_err(context: &str, err: sqlx::Error) -> CoreError {
    CoreError::Other(format!("sqlite ({context}): {err}"))
}

fn parse_ts(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS watchlist (
        symbol TEXT PRIMARY KEY,
        name TEXT,
        exchange TEXT,
        sort_order INTEGER NOT NULL DEFAULT 0,
        added_at TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL,
        updated_at TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS analyses (
        id TEXT PRIMARY KEY,
        symbol TEXT NOT NULL,
        kind TEXT NOT NULL,
        model TEXT NOT NULL,
        result_json TEXT NOT NULL,
        input_tokens INTEGER NOT NULL DEFAULT 0,
        output_tokens INTEGER NOT NULL DEFAULT 0,
        cost_usd REAL NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_analyses_symbol_created ON analyses(symbol, created_at DESC)",
    "CREATE TABLE IF NOT EXISTS candles (
        symbol TEXT NOT NULL,
        interval TEXT NOT NULL,
        time INTEGER NOT NULL,
        open REAL NOT NULL,
        high REAL NOT NULL,
        low REAL NOT NULL,
        close REAL NOT NULL,
        volume INTEGER NOT NULL,
        PRIMARY KEY (symbol, interval, time)
    )",
    "CREATE TABLE IF NOT EXISTS llm_usage (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        model TEXT NOT NULL,
        purpose TEXT NOT NULL,
        input_tokens INTEGER NOT NULL DEFAULT 0,
        output_tokens INTEGER NOT NULL DEFAULT 0,
        cache_read_tokens INTEGER NOT NULL DEFAULT 0,
        cache_write_tokens INTEGER NOT NULL DEFAULT 0,
        cost_usd REAL NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_llm_usage_created ON llm_usage(created_at)",
    "CREATE TABLE IF NOT EXISTS insights (
        scope_key TEXT NOT NULL,
        data_hash TEXT NOT NULL,
        scope TEXT NOT NULL,
        symbol TEXT,
        insight_json TEXT NOT NULL,
        score REAL NOT NULL DEFAULT 0,
        source TEXT NOT NULL DEFAULT 'template',
        generated_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (scope_key, data_hash)
    )",
    "CREATE INDEX IF NOT EXISTS idx_insights_scope_updated ON insights(scope_key, updated_at DESC)",
];

#[derive(Debug, Clone, PartialEq)]
pub struct InsightCacheRow {
    pub scope_key: String,
    pub data_hash: String,
    pub scope: String,
    pub symbol: Option<String>,
    pub insight_json: String,
    pub score: f64,
    pub source: String,
    pub generated_at: String,
    pub updated_at: String,
}

fn map_insight_row(row: &sqlx::sqlite::SqliteRow) -> InsightCacheRow {
    InsightCacheRow {
        scope_key: row.get("scope_key"),
        data_hash: row.get("data_hash"),
        scope: row.get("scope"),
        symbol: row.get("symbol"),
        insight_json: row.get("insight_json"),
        score: row.get("score"),
        source: row.get("source"),
        generated_at: row.get("generated_at"),
        updated_at: row.get("updated_at"),
    }
}

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Open (creating if needed) the SQLite file at `path`.
    pub async fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| CoreError::Other(format!("tạo thư mục dữ liệu: {e}")))?;
            }
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await
            .map_err(|e| db_err("open", e))?;
        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    /// Connect to an arbitrary sqlx SQLite URL (used for `sqlite::memory:` in tests).
    pub async fn connect(url: &str) -> Result<Self, CoreError> {
        let opts = SqliteConnectOptions::from_str(url)
            .map_err(|e| CoreError::Config(format!("sqlite url: {e}")))?
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|e| db_err("connect", e))?;
        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    async fn migrate(&self) -> Result<(), CoreError> {
        for stmt in SCHEMA {
            sqlx::query(stmt)
                .execute(&self.pool)
                .await
                .map_err(|e| db_err("migrate", e))?;
        }
        Ok(())
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    // ------------------------------------------------------------------ watchlist
    pub async fn watchlist(&self) -> Result<Vec<WatchlistItem>, CoreError> {
        let rows = sqlx::query("SELECT symbol, name, exchange, sort_order, added_at FROM watchlist ORDER BY sort_order, symbol")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| db_err("watchlist", e))?;
        Ok(rows
            .into_iter()
            .map(|r| WatchlistItem {
                symbol: r.get("symbol"),
                name: r.get("name"),
                exchange: r.get("exchange"),
                sort_order: r.get("sort_order"),
                added_at: parse_ts(&r.get::<String, _>("added_at")),
            })
            .collect())
    }

    /// Add a symbol to the end of the watchlist (no-op if already present).
    pub async fn add_to_watchlist(
        &self,
        symbol: &str,
        name: Option<&str>,
        exchange: Option<&str>,
    ) -> Result<(), CoreError> {
        let symbol = symbol.trim().to_uppercase();
        if symbol.is_empty() {
            return Err(CoreError::Config("mã chứng khoán rỗng".into()));
        }
        sqlx::query(
            "INSERT INTO watchlist (symbol, name, exchange, sort_order, added_at)
             VALUES (?, ?, ?, (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM watchlist), ?)
             ON CONFLICT(symbol) DO NOTHING",
        )
        .bind(&symbol)
        .bind(name)
        .bind(exchange)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| db_err("watchlist add", e))?;
        Ok(())
    }

    pub async fn remove_from_watchlist(&self, symbol: &str) -> Result<(), CoreError> {
        sqlx::query("DELETE FROM watchlist WHERE symbol = ?")
            .bind(symbol.trim().to_uppercase())
            .execute(&self.pool)
            .await
            .map_err(|e| db_err("watchlist remove", e))?;
        Ok(())
    }

    /// Persist a new explicit order; symbols not present in the table are ignored.
    pub async fn reorder_watchlist(&self, symbols: &[String]) -> Result<(), CoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| db_err("reorder begin", e))?;
        for (idx, symbol) in symbols.iter().enumerate() {
            sqlx::query("UPDATE watchlist SET sort_order = ? WHERE symbol = ?")
                .bind(idx as i64)
                .bind(symbol.trim().to_uppercase())
                .execute(&mut *tx)
                .await
                .map_err(|e| db_err("reorder", e))?;
        }
        tx.commit().await.map_err(|e| db_err("reorder commit", e))?;
        Ok(())
    }

    // ------------------------------------------------------------------ settings
    pub async fn get_setting(&self, key: &str) -> Result<Option<String>, CoreError> {
        let row = sqlx::query("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| db_err("setting get", e))?;
        Ok(row.map(|r| r.get("value")))
    }

    pub async fn all_settings(
        &self,
    ) -> Result<std::collections::HashMap<String, String>, CoreError> {
        let rows = sqlx::query("SELECT key, value FROM settings")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| db_err("settings all", e))?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get::<String, _>("key"), r.get::<String, _>("value")))
            .collect())
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<(), CoreError> {
        sqlx::query(
            "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| db_err("setting set", e))?;
        Ok(())
    }

    // ------------------------------------------------------------------ candles
    pub async fn save_candles(
        &self,
        symbol: &str,
        interval: &str,
        bars: &[OhlcvBar],
    ) -> Result<(), CoreError> {
        if bars.is_empty() {
            return Ok(());
        }
        let symbol = symbol.trim().to_uppercase();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| db_err("candles begin", e))?;
        for bar in bars {
            sqlx::query(
                "INSERT INTO candles (symbol, interval, time, open, high, low, close, volume)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(symbol, interval, time) DO UPDATE SET
                   open = excluded.open, high = excluded.high, low = excluded.low,
                   close = excluded.close, volume = excluded.volume",
            )
            .bind(&symbol)
            .bind(interval)
            .bind(bar.time)
            .bind(bar.open)
            .bind(bar.high)
            .bind(bar.low)
            .bind(bar.close)
            .bind(bar.volume)
            .execute(&mut *tx)
            .await
            .map_err(|e| db_err("candles upsert", e))?;
        }
        tx.commit().await.map_err(|e| db_err("candles commit", e))?;
        Ok(())
    }

    /// Latest `limit` bars in ascending time order.
    pub async fn load_candles(
        &self,
        symbol: &str,
        interval: &str,
        limit: u32,
    ) -> Result<Vec<OhlcvBar>, CoreError> {
        let rows = sqlx::query(
            "SELECT time, open, high, low, close, volume FROM candles
             WHERE symbol = ? AND interval = ? ORDER BY time DESC LIMIT ?",
        )
        .bind(symbol.trim().to_uppercase())
        .bind(interval)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| db_err("candles load", e))?;
        let mut bars: Vec<OhlcvBar> = rows
            .into_iter()
            .map(|r| OhlcvBar {
                time: r.get("time"),
                open: r.get("open"),
                high: r.get("high"),
                low: r.get("low"),
                close: r.get("close"),
                volume: r.get("volume"),
            })
            .collect();
        bars.reverse();
        Ok(bars)
    }

    // ------------------------------------------------------------------ analyses + usage
    pub async fn save_analysis(&self, a: &AnalysisRecord) -> Result<(), CoreError> {
        sqlx::query(
            "INSERT INTO analyses (id, symbol, kind, model, result_json, input_tokens, output_tokens, cost_usd, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&a.id)
            .bind(a.symbol.trim().to_uppercase())
            .bind(&a.kind)
            .bind(&a.model)
            .bind(serde_json::to_string(&a.result_json).unwrap_or_else(|_| "null".into()))
            .bind(a.input_tokens)
            .bind(a.output_tokens)
            .bind(a.cost_usd)
            .bind(a.created_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| db_err("analysis save", e))?;
        Ok(())
    }

    pub async fn list_analyses(
        &self,
        symbol: Option<&str>,
        limit: u32,
    ) -> Result<Vec<AnalysisRecord>, CoreError> {
        let limit = limit.clamp(1, 200) as i64;
        let rows = match symbol {
            Some(sym) => {
                sqlx::query(
                    "SELECT id, symbol, kind, model, result_json, input_tokens, output_tokens, cost_usd, created_at
                     FROM analyses WHERE symbol = ? ORDER BY created_at DESC LIMIT ?",
                )
                .bind(sym.trim().to_uppercase())
                .bind(limit)
                .fetch_all(&self.pool)
                .await
            }
            None => {
                sqlx::query(
                    "SELECT id, symbol, kind, model, result_json, input_tokens, output_tokens, cost_usd, created_at
                     FROM analyses ORDER BY created_at DESC LIMIT ?",
                )
                .bind(limit)
                .fetch_all(&self.pool)
                .await
            }
        }
        .map_err(|e| db_err("analyses list", e))?;
        Ok(rows
            .into_iter()
            .map(|r| AnalysisRecord {
                id: r.get("id"),
                symbol: r.get("symbol"),
                kind: r.get("kind"),
                model: r.get("model"),
                result_json: serde_json::from_str(&r.get::<String, _>("result_json"))
                    .unwrap_or(serde_json::Value::Null),
                input_tokens: r.get("input_tokens"),
                output_tokens: r.get("output_tokens"),
                cost_usd: r.get("cost_usd"),
                created_at: parse_ts(&r.get::<String, _>("created_at")),
            })
            .collect())
    }

    pub async fn record_usage(&self, u: &UsageRecord) -> Result<(), CoreError> {
        sqlx::query(
            "INSERT INTO llm_usage (model, purpose, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&u.model)
        .bind(&u.purpose)
        .bind(u.input_tokens)
        .bind(u.output_tokens)
        .bind(u.cache_read_tokens)
        .bind(u.cache_write_tokens)
        .bind(u.cost_usd)
        .bind(u.created_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| db_err("usage record", e))?;
        Ok(())
    }

    pub async fn usage_since(&self, since: DateTime<Utc>) -> Result<UsageSummary, CoreError> {
        let row = sqlx::query(
            "SELECT COALESCE(SUM(input_tokens), 0) AS input_tokens,
                    COALESCE(SUM(output_tokens), 0) AS output_tokens,
                    COALESCE(SUM(cache_read_tokens), 0) AS cache_read_tokens,
                    COALESCE(SUM(cache_write_tokens), 0) AS cache_write_tokens,
                    COALESCE(SUM(cost_usd), 0.0) AS cost_usd,
                    COUNT(*) AS requests
             FROM llm_usage WHERE created_at >= ?",
        )
        .bind(since.to_rfc3339())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| db_err("usage sum", e))?;
        Ok(UsageSummary {
            input_tokens: row.get("input_tokens"),
            output_tokens: row.get("output_tokens"),
            cache_read_tokens: row.get("cache_read_tokens"),
            cache_write_tokens: row.get("cache_write_tokens"),
            cost_usd: row.get("cost_usd"),
            requests: row.get("requests"),
        })
    }

    // ------------------------------------------------------------------ insights cache
    /// Insert or update the cached insight for `(scope_key, data_hash)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn save_insight(
        &self,
        scope_key: &str,
        data_hash: &str,
        scope: &str,
        symbol: Option<&str>,
        insight_json: &str,
        score: f64,
        source: &str,
        generated_at: &str,
    ) -> Result<(), CoreError> {
        sqlx::query(
            "INSERT INTO insights (scope_key, data_hash, scope, symbol, insight_json, score, source, generated_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(scope_key, data_hash) DO UPDATE SET
               insight_json = excluded.insight_json,
               score = excluded.score,
               source = excluded.source,
               generated_at = excluded.generated_at,
               updated_at = excluded.updated_at",
        )
        .bind(scope_key)
        .bind(data_hash)
        .bind(scope)
        .bind(symbol)
        .bind(insight_json)
        .bind(score)
        .bind(source)
        .bind(generated_at)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| db_err("insight save", e))?;
        Ok(())
    }

    pub async fn get_insight(
        &self,
        scope_key: &str,
        data_hash: &str,
    ) -> Result<Option<InsightCacheRow>, CoreError> {
        let row = sqlx::query(
            "SELECT scope_key, data_hash, scope, symbol, insight_json, score, source, generated_at, updated_at
             FROM insights WHERE scope_key = ? AND data_hash = ?",
        )
        .bind(scope_key)
        .bind(data_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| db_err("insight get", e))?;
        Ok(row.as_ref().map(map_insight_row))
    }

    pub async fn latest_insight(
        &self,
        scope_key: &str,
    ) -> Result<Option<InsightCacheRow>, CoreError> {
        let row = sqlx::query(
            "SELECT scope_key, data_hash, scope, symbol, insight_json, score, source, generated_at, updated_at
             FROM insights WHERE scope_key = ? ORDER BY updated_at DESC, rowid DESC LIMIT 1",
        )
        .bind(scope_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| db_err("insight latest", e))?;
        Ok(row.as_ref().map(map_insight_row))
    }

    /// Keep the newest `keep` cache rows per scope (bounds the local DB).
    pub async fn prune_insights(&self, keep: i64) -> Result<(), CoreError> {
        let keep = keep.clamp(1, 50);
        sqlx::query(
            "DELETE FROM insights WHERE rowid NOT IN (
                SELECT rowid FROM (
                    SELECT rowid, ROW_NUMBER() OVER (PARTITION BY scope_key ORDER BY updated_at DESC, rowid DESC) AS rn
                    FROM insights
                ) WHERE rn <= ?
            )",
        )
        .bind(keep)
        .execute(&self.pool)
        .await
        .map_err(|e| db_err("insight prune", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn memory() -> Store {
        Store::connect("sqlite::memory:").await.unwrap()
    }

    #[tokio::test]
    async fn watchlist_add_dedupe_remove_reorder() {
        let store = memory().await;
        store
            .add_to_watchlist("VCB", Some("Vietcombank"), Some("HOSE"))
            .await
            .unwrap();
        store
            .add_to_watchlist("fpt", Some("FPT"), Some("HOSE"))
            .await
            .unwrap();
        store.add_to_watchlist("vcb", None, None).await.unwrap(); // duplicate ignored
        store.add_to_watchlist("HPG", None, None).await.unwrap();
        let list = store.watchlist().await.unwrap();
        assert_eq!(
            list.iter().map(|i| i.symbol.as_str()).collect::<Vec<_>>(),
            vec!["VCB", "FPT", "HPG"]
        );
        assert_eq!(list[0].name.as_deref(), Some("Vietcombank"));

        store
            .reorder_watchlist(&["HPG".into(), "VCB".into(), "FPT".into(), "UNKNOWN".into()])
            .await
            .unwrap();
        let list = store.watchlist().await.unwrap();
        assert_eq!(
            list.iter().map(|i| i.symbol.as_str()).collect::<Vec<_>>(),
            vec!["HPG", "VCB", "FPT"]
        );

        store.remove_from_watchlist("fpt").await.unwrap();
        let list = store.watchlist().await.unwrap();
        assert_eq!(list.len(), 2);
        assert!(store.add_to_watchlist("  ", None, None).await.is_err());
    }

    #[tokio::test]
    async fn settings_upsert() {
        let store = memory().await;
        assert_eq!(store.get_setting("theme").await.unwrap(), None);
        store.set_setting("theme", "dark").await.unwrap();
        store.set_setting("theme", "light").await.unwrap();
        assert_eq!(
            store.get_setting("theme").await.unwrap().as_deref(),
            Some("light")
        );
    }

    #[tokio::test]
    async fn candles_upsert_and_load_latest_ascending() {
        let store = memory().await;
        let bar = |t: i64, c: f64| OhlcvBar {
            time: t,
            open: c,
            high: c,
            low: c,
            close: c,
            volume: 10,
        };
        store
            .save_candles("vcb", "1D", &[bar(100, 1.0), bar(200, 2.0), bar(300, 3.0)])
            .await
            .unwrap();
        store
            .save_candles("VCB", "1D", &[bar(300, 3.5)])
            .await
            .unwrap(); // overwrite
        store
            .save_candles("VCB", "1W", &[bar(100, 9.0)])
            .await
            .unwrap();
        let bars = store.load_candles("VCB", "1D", 2).await.unwrap();
        assert_eq!(
            bars.iter().map(|b| b.time).collect::<Vec<_>>(),
            vec![200, 300]
        );
        assert_eq!(bars[1].close, 3.5);
        assert_eq!(store.load_candles("VCB", "1W", 10).await.unwrap().len(), 1);
        assert_eq!(
            store.load_candles("VCB", "1D", 1).await.unwrap()[0].time,
            300
        );
        store.save_candles("VCB", "1D", &[]).await.unwrap();
    }

    #[tokio::test]
    async fn analyses_are_listed_newest_first_and_filterable() {
        let store = memory().await;
        let now = Utc::now();
        for (i, (sym, kind, ts)) in [
            ("VCB", "analysis", now - chrono::Duration::minutes(2)),
            ("HPG", "analysis", now - chrono::Duration::minutes(1)),
            ("VCB", "chat", now),
        ]
        .iter()
        .enumerate()
        {
            store
                .save_analysis(&AnalysisRecord {
                    id: format!("id-{i}"),
                    symbol: sym.to_string(),
                    kind: kind.to_string(),
                    model: "opencode/deepseek-v4.1-flash-free".into(),
                    result_json: serde_json::json!({"trend": "up", "n": i}),
                    input_tokens: 100,
                    output_tokens: 50,
                    cost_usd: 0.01,
                    created_at: *ts,
                })
                .await
                .unwrap();
        }
        let all = store.list_analyses(None, 10).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, "id-2");
        assert_eq!(all[0].result_json["trend"], "up");
        let vcb = store.list_analyses(Some("vcb"), 10).await.unwrap();
        assert_eq!(
            vcb.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["id-2", "id-0"]
        );
    }

    #[tokio::test]
    async fn usage_sums_within_window_only() {
        let store = memory().await;
        let now = Utc::now();
        let rec = |purpose: &str, created_at: DateTime<Utc>, cost: f64| UsageRecord {
            model: "opencode/deepseek-v4.1-flash-free".into(),
            purpose: purpose.into(),
            input_tokens: 1000,
            output_tokens: 200,
            cache_read_tokens: 500,
            cache_write_tokens: 0,
            cost_usd: cost,
            created_at,
        };
        store
            .record_usage(&rec("old", now - chrono::Duration::days(2), 5.0))
            .await
            .unwrap();
        store
            .record_usage(&rec("analysis", now - chrono::Duration::minutes(5), 0.25))
            .await
            .unwrap();
        store.record_usage(&rec("chat", now, 0.15)).await.unwrap();
        let today = store
            .usage_since(now - chrono::Duration::hours(24))
            .await
            .unwrap();
        assert_eq!(today.requests, 2);
        assert!((today.cost_usd - 0.40).abs() < 1e-9);
        assert_eq!(today.input_tokens, 2000);
        assert_eq!(today.output_tokens, 400);
        assert_eq!(today.cache_read_tokens, 1000);
    }

    #[tokio::test]
    async fn open_persists_to_file_and_reopens() {
        let dir = std::env::temp_dir().join(format!("vni-copilot-store-test-{}", uuid_like()));
        let path = dir.join("nested").join("app.db");
        {
            let store = Store::open(&path).await.unwrap();
            store.add_to_watchlist("VCB", None, None).await.unwrap();
            store.set_setting("layout", "{}").await.unwrap();
        }
        let store = Store::open(&path).await.unwrap();
        assert_eq!(store.watchlist().await.unwrap().len(), 1);
        assert_eq!(
            store.get_setting("layout").await.unwrap().as_deref(),
            Some("{}")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn insights_roundtrip_upsert_and_prune() {
        let store = memory().await;
        for i in 0..6 {
            store
                .save_insight(
                    "VCB",
                    &format!("hash-{i}"),
                    "symbol",
                    Some("VCB"),
                    &format!("{{\"summary\":\"{i}\"}}"),
                    55.0,
                    if i % 2 == 0 { "template" } else { "local:fast" },
                    "2026-12-18T04:00:00Z",
                )
                .await
                .unwrap();
        }
        store
            .save_insight(
                "VCB",
                "hash-5",
                "symbol",
                Some("VCB"),
                "{\"summary\":\"updated\"}",
                60.0,
                "local:quality",
                "2026-12-18T04:01:00Z",
            )
            .await
            .unwrap();
        let got = store.get_insight("VCB", "hash-5").await.unwrap().unwrap();
        assert_eq!(got.source, "local:quality");
        assert!(got.insight_json.contains("updated"));
        let latest = store.latest_insight("VCB").await.unwrap().unwrap();
        assert_eq!(latest.data_hash, "hash-5");
        assert!(store.get_insight("VCB", "missing").await.unwrap().is_none());

        store.prune_insights(2).await.unwrap();
        let mut kept = 0;
        for i in 0..6 {
            if store
                .get_insight("VCB", &format!("hash-{i}"))
                .await
                .unwrap()
                .is_some()
            {
                kept += 1;
            }
        }
        assert_eq!(kept, 2);
        assert!(store.get_insight("VCB", "hash-5").await.unwrap().is_some());
    }

    fn uuid_like() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }
}
