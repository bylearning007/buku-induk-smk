use sqlx::any::{AnyPoolOptions, AnyRow};
use sqlx::Row;
use std::error::Error;

pub struct Db {
    pub pool: sqlx::Pool<sqlx::any::Any>,
    pub sqlite: bool,
}

/// Mengganti placeholder gaya PostgreSQL ($1, $2, ...) menjadi ? untuk SQLite.
/// Setiap placeholder harus muncul tepat satu kali dan berurutan.
pub fn rewrite_sqlite(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            let mut digits = String::new();
            while let Some(&n) = chars.peek() {
                if n.is_ascii_digit() {
                    digits.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                out.push('$');
            } else {
                out.push('?');
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Db {
    pub async fn connect(url: &str) -> Result<Self, Box<dyn Error>> {
        sqlx::any::install_default_drivers();
        let sqlite = url.starts_with("sqlite");
        if sqlite {
            // Pastikan folder induk file sqlite ada.
            let path = url
                .trim_start_matches("sqlite://")
                .trim_start_matches("sqlite:")
                .split('?')
                .next()
                .unwrap_or("data/app.db");
            if !path.is_empty() && path != ":memory:" {
                if let Some(parent) = std::path::Path::new(path).parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = tokio::fs::create_dir_all(parent).await;
                    }
                }
            }
        }
        let pool = AnyPoolOptions::new()
            .max_connections(5)
            .connect(url)
            .await?;
        Ok(Db { pool, sqlite })
    }

    pub fn q(&self, sql: &str) -> String {
        if self.sqlite {
            rewrite_sqlite(sql)
        } else {
            sql.to_string()
        }
    }

    pub async fn init_schema(&self) -> Result<(), Box<dyn Error>> {
        let ddl = include_str!("../migrations/portable_001.sql");
        for stmt in ddl.split(';') {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            sqlx::query(&self.q(s)).execute(&self.pool).await?;
        }
        // Kolom tambahan Fase 2 (idempoten: abaikan error bila kolom sudah ada).
        let alters = [
            "ALTER TABLE users ADD COLUMN totp_secret TEXT",
            "ALTER TABLE users ADD COLUMN totp_pending TEXT",
            "ALTER TABLE users ADD COLUMN totp_enabled BIGINT",
            "ALTER TABLE users ADD COLUMN totp_last_step BIGINT",
            "ALTER TABLE sessions ADD COLUMN kind TEXT",
            "ALTER TABLE import_batches ADD COLUMN payload TEXT",
            "ALTER TABLE pkl ADD COLUMN industri_id TEXT",
            "ALTER TABLE users ADD COLUMN siswa_id TEXT",
            "ALTER TABLE users ADD COLUMN email TEXT",
            "ALTER TABLE industri_pkl ADD COLUMN user_id TEXT",
        ];
        for stmt in alters {
            let _ = sqlx::query(&self.q(stmt)).execute(&self.pool).await;
        }
        Ok(())
    }
}

pub fn now_str() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Waktu lokal (bukan UTC) untuk menghitung tanggal/hari "hari ini"
/// agar konsisten dengan lingkungan pengguna (mis. WIB di Indonesia).
pub fn now_local() -> chrono::DateTime<chrono::Local> {
    chrono::Local::now()
}

pub fn today_str() -> String {
    now_local().format("%Y-%m-%d").to_string()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// --- Helper membaca kolom AnyRow secara portabel (TEXT/BIGINT) ---

pub fn col_s(r: &AnyRow, col: &str) -> String {
    r.try_get::<String, _>(col).unwrap_or_default()
}

pub fn col_so(r: &AnyRow, col: &str) -> Option<String> {
    match r.try_get::<Option<String>, _>(col) {
        Ok(v) => v.filter(|s| !s.is_empty()),
        Err(_) => None,
    }
}

pub fn col_i(r: &AnyRow, col: &str) -> i64 {
    // BIGINT dari PG terbaca i64; nilai kecil dari SQLite juga i64.
    if let Ok(v) = r.try_get::<i64, _>(col) {
        return v;
    }
    if let Ok(v) = r.try_get::<i32, _>(col) {
        return v as i64;
    }
    if let Ok(v) = r.try_get::<Option<i64>, _>(col) {
        return v.unwrap_or(0);
    }
    r.try_get::<String, _>(col)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

pub fn col_io(r: &AnyRow, col: &str) -> Option<i64> {
    if let Ok(v) = r.try_get::<Option<i64>, _>(col) {
        return v;
    }
    if let Ok(v) = r.try_get::<i64, _>(col) {
        return Some(v);
    }
    r.try_get::<Option<String>, _>(col).ok().flatten().and_then(|s| {
        if s.is_empty() {
            None
        } else {
            s.parse::<i64>().ok()
        }
    })
}

/// Pencatatan audit trail. Tidak pernah gagal ke pemanggil (best effort).
pub async fn audit(
    db: &Db,
    sekolah_id: &str,
    user_id: &str,
    nama_user: &str,
    aksi: &str,
    entitas: &str,
    entitas_id: &str,
    detail: &str,
) {
    let id = new_id();
    let _ = sqlx::query(&db.q(
        "INSERT INTO audit_log (id, sekolah_id, user_id, nama_user, aksi, entitas, entitas_id, detail, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(&id)
    .bind(sekolah_id)
    .bind(user_id)
    .bind(nama_user)
    .bind(aksi)
    .bind(entitas)
    .bind(entitas_id)
    .bind(detail)
    .bind(now_str())
    .execute(&db.pool)
    .await;
}

#[cfg(test)]
mod tests {
    use super::rewrite_sqlite;

    #[test]
    fn rewrite_placeholders() {
        assert_eq!(
            rewrite_sqlite("SELECT * FROM t WHERE a=$1 AND b=$2 AND c=$10"),
            "SELECT * FROM t WHERE a=? AND b=? AND c=?"
        );
        assert_eq!(rewrite_sqlite("SELECT '$x'"), "SELECT '$x'");
    }
}
