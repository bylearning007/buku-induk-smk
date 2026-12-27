use super::{err_response, flash_of, html_response, redirect_to};
use crate::auth::AuthUser;
use crate::db::{audit, col_i};
use crate::views::{shell_for, BackupItem, BackupTemplate};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn fmt_size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

async fn list_backups(backup_dir: &str) -> Vec<BackupItem> {
    let mut items: Vec<BackupItem> = Vec::new();
    let mut rd = match tokio::fs::read_dir(backup_dir).await {
        Ok(r) => r,
        Err(_) => return items,
    };
    while let Ok(Some(entry)) = rd.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("backup-") {
            continue;
        }
        if let Ok(meta) = entry.metadata().await {
            let modified = meta
                .modified()
                .ok()
                .map(|t| {
                    let dt: chrono::DateTime<chrono::Utc> = t.into();
                    dt.format("%Y-%m-%d %H:%M:%S").to_string()
                })
                .unwrap_or_default();
            items.push(BackupItem {
                nama: name,
                ukuran: meta.len() as i64,
                modified,
            });
        }
    }
    items.sort_by(|a, b| b.nama.cmp(&a.nama));
    items
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let count = |sql: &'static str| {
        let st = st.clone();
        let sekolah = user.sekolah_id.clone();
        async move {
            let rows = sqlx::query(&st.db.q(sql))
                .bind(&sekolah)
                .fetch_all(&st.db.pool)
                .await
                .unwrap_or_default();
            rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0)
        }
    };
    let total_siswa = count("SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1").await;
    let total_pengguna = count("SELECT COUNT(*) AS c FROM users WHERE sekolah_id = $1").await;
    let total_dokumen = count(
        "SELECT COUNT(*) AS c FROM dokumen d JOIN siswa s ON s.id = d.siswa_id WHERE s.sekolah_id = $1",
    )
    .await;

    // Ukuran arsip unggahan
    let mut arsip_bytes: u64 = 0;
    if let Ok(mut rd) = tokio::fs::read_dir(&st.upload_dir).await {
        while let Ok(Some(entry)) = rd.next_entry().await {
            if let Ok(meta) = entry.metadata().await {
                arsip_bytes += meta.len();
            }
        }
    }

    html_response(BackupTemplate {
        shell: shell_for(&st.db, &user, "Backup & Kesehatan Sistem", flash_of(&params)).await,
        db_kind: if st.db.sqlite {
            "SQLite".to_string()
        } else {
            "PostgreSQL".to_string()
        },
        total_siswa,
        total_pengguna,
        total_dokumen,
        total_arsip: fmt_size(arsip_bytes as i64),
        backups: list_backups(&st.backup_dir).await,
    })
}

pub async fn buat(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let stamp = crate::db::now_str()
        .replace(['-', ':', ' '], "");
    let ext = if st.db.sqlite { "db" } else { "sql" };
    let fname = format!("backup-{}.{}", stamp, ext);
    let path = std::path::Path::new(&st.backup_dir).join(&fname);
    let path_str = path.to_string_lossy().to_string();

    let result: Result<(), String> = if st.db.sqlite {
        let sql = format!("VACUUM INTO '{}'", path_str.replace('\'', "''"));
        match sqlx::query(&st.db.q(&sql)).execute(&st.db.pool).await {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("VACUUM INTO gagal: {}", e)),
        }
    } else {
        match tokio::process::Command::new("pg_dump")
            .arg(&st.database_url)
            .arg("-f")
            .arg(&path_str)
            .output()
            .await
        {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(format!(
                "pg_dump gagal: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => Err(format!("pg_dump tidak tersedia: {}", e)),
        }
    };

    match result {
        Ok(()) => {
            audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "backup_dibuat", "sistem", "", &fname).await;
            super::notify_role(&st.db, &user.sekolah_id, "tu", "Backup berhasil", &format!("Berkas cadangan {} berhasil dibuat.", fname)).await;
            redirect_to(&format!("/backup?msg=Backup+berhasil+dibuat:+{}", fname))
        }
        Err(e) => {
            audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "backup_gagal", "sistem", "", &e).await;
            super::notify_role(&st.db, &user.sekolah_id, "tu", "Backup gagal", &e).await;
            redirect_to(&format!("/backup?msg=Backup+gagal:+{}", e.replace(' ', "+").chars().take(90).collect::<String>()))
        }
    }
}

pub async fn download(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(nama): Path<String>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    if nama.contains('/')
        || nama.contains('\\')
        || nama.contains("..")
        || !nama.starts_with("backup-")
    {
        return err_response(StatusCode::BAD_REQUEST, "Nama berkas tidak valid.");
    }
    let path = std::path::Path::new(&st.backup_dir).join(&nama);
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mut resp = Response::new(Body::from(bytes));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("application/octet-stream"),
            );
            if let Ok(v) = header::HeaderValue::from_str(&format!(
                "attachment; filename=\"{}\"",
                nama
            )) {
                resp.headers_mut().insert(header::CONTENT_DISPOSITION, v);
            }
            resp.into_response()
        }
        Err(_) => err_response(StatusCode::NOT_FOUND, "Berkas cadangan tidak ditemukan."),
    }
}
