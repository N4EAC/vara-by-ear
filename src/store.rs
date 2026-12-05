use crate::model::{Event, Settings};
use rusqlite::{params, Connection};
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("net", "vara-by-ear", "VARA by Ear")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".vara-by-ear"))
}
pub struct Store {
    connection: Connection,
    pub directory: PathBuf,
}
impl Store {
    pub fn open() -> Result<Self, String> {
        let directory = data_dir();
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let connection =
            Connection::open(directory.join("traffic.sqlite3")).map_err(|e| e.to_string())?;
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS traffic (id TEXT PRIMARY KEY, timestamp REAL NOT NULL, event TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS traffic_time ON traffic(timestamp);").map_err(|e| e.to_string())?;
        Ok(Self {
            connection,
            directory,
        })
    }
    pub fn append(&self, event: &Event) -> Result<(), String> {
        let json = serde_json::to_string(event).map_err(|e| e.to_string())?;
        self.connection
            .execute(
                "INSERT OR IGNORE INTO traffic VALUES (?1, ?2, ?3)",
                params![event.id, event.timestamp, json],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    pub fn recent(&self) -> Result<Vec<Event>, String> {
        let mut stmt = self.connection.prepare("SELECT event FROM (SELECT timestamp,event FROM traffic ORDER BY timestamp DESC LIMIT 2000) ORDER BY timestamp").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            serde_json::from_str(&r.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        })
        .collect()
    }
    pub fn export(&self, path: &std::path::Path) -> Result<(), String> {
        use std::io::Write;
        let mut output =
            std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
        let mut stmt = self
            .connection
            .prepare("SELECT event FROM traffic ORDER BY timestamp")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for row in rows {
            writeln!(output, "{}", row.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        output.flush().map_err(|e| e.to_string())
    }
}
pub fn load_settings() -> Settings {
    std::fs::read(data_dir().join("settings.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("settings.tmp");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(path, dir.join("settings.json")).map_err(|e| e.to_string())
}
