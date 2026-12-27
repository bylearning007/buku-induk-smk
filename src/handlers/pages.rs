use super::{err_of, flash_of, html_response, BindAll, redirect_to, BV};
use crate::auth::{hash_password, token_from_headers, verify_password, AuthUser};
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::AuditRow;
use crate::views::{
    DashboardTemplate, LoginTemplate, ProfilTemplate, Shell, shell_for, StatItem,
};
use crate::AppState;
use axum::extract::{Extension, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

pub async fn health() -> impl IntoResponse {
    axum::Json(serde_json::json!({
        "status": "ok",
        "app": "buku-induk-smk",
        "fase": 1,
        "stack": "Axum + SQLx (SQLite/PostgreSQL) + Askama SSR"
    }))
}

pub async fn css() -> Response {
    let mut resp = axum::response::Response::new(axum::body::Body::from(
        include_str!("../../static/app.css"),
    ));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    resp
}

pub async fn login_page(
    State(st): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let rows = sqlx::query(&st.db.q("SELECT nama FROM sekolah ORDER BY created_at LIMIT 1"))
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let sekolah_nama = rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "nama"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SMK".to_string());
    html_response(LoginTemplate {
        error: err_of(&params),
        sekolah_nama,
    })
}

#[derive(Deserialize)]
pub struct LoginForm {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

pub async fn login_submit(
    State(st): State<Arc<AppState>>,
    Form(f): Form<LoginForm>,
) -> Response {
    let username = f.username.trim().to_string();
    if username.is_empty() || f.password.is_empty() {
        return redirect_to("/login?err=Username+dan+password+wajib+diisi");
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT id, sekolah_id, nama, password_hash, aktif, totp_enabled FROM users WHERE username = $1",
    ))
    .bind(&username)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let row = match rows.into_iter().next() {
        Some(r) => r,
        None => return redirect_to("/login?err=Username+atau+password+salah"),
    };
    let aktif = col_i(&row, "aktif") != 0;
    let stored = crate::db::col_s(&row, "password_hash");
    if !aktif || !verify_password(&f.password, &stored) {
        return redirect_to("/login?err=Username+atau+password+salah");
    }
    let user_id = crate::db::col_s(&row, "id");
    let sekolah_id = crate::db::col_s(&row, "sekolah_id");
    let nama = crate::db::col_s(&row, "nama");
    // Fase 2: pengguna dengan 2FA aktif wajib melewati verifikasi kode TOTP.
    if col_i(&row, "totp_enabled") != 0 {
        let pre = new_id();
        let pre_expires = (chrono::Utc::now() + chrono::Duration::minutes(10))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO sessions (token, user_id, sekolah_id, expires_at, created_at, kind) VALUES ($1,$2,$3,$4,$5,$6)",
        ))
        .bind(&pre)
        .bind(&user_id)
        .bind(&sekolah_id)
        .bind(&pre_expires)
        .bind(now_str())
        .bind("preauth")
        .execute(&st.db.pool)
        .await;
        let mut resp = redirect_to("/login/2fa");
        let cookie = format!("preauth={}; HttpOnly; Path=/; SameSite=Lax; Max-Age=600", pre);
        if let Ok(v) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
        return resp;
    }
    let token = new_id();
    let expires = (chrono::Utc::now() + chrono::Duration::days(7))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO sessions (token, user_id, sekolah_id, expires_at, created_at, kind) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(&token)
    .bind(&user_id)
    .bind(&sekolah_id)
    .bind(&expires)
    .bind(now_str())
    .bind("web")
    .execute(&st.db.pool)
    .await;
    audit(
        &st.db,
        &sekolah_id,
        &user_id,
        &nama,
        "login",
        "user",
        &user_id,
        "Masuk ke sistem",
    )
    .await;
    let mut resp = redirect_to("/dashboard");
    let cookie = format!(
        "session={}; HttpOnly; Path=/; SameSite=Lax; Max-Age=604800",
        token
    );
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, v);
    }
    resp
}

pub async fn logout(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
) -> Response {
    if let Some(token) = token_from_headers(&headers) {
        let _ = sqlx::query(&st.db.q("DELETE FROM sessions WHERE token = $1"))
            .bind(&token)
            .execute(&st.db.pool)
            .await;
    }
    audit(
        &st.db,
        &user.sekolah_id,
        &user.user_id,
        &user.nama,
        "logout",
        "user",
        &user.user_id,
        "Keluar dari sistem",
    )
    .await;
    let mut resp = redirect_to("/login");
    if let Ok(v) =
        HeaderValue::from_str("session=; HttpOnly; Path=/; SameSite=Lax; Max-Age=0")
    {
        resp.headers_mut().insert(header::SET_COOKIE, v);
    }
    resp
}

async fn count_filtered(st: &AppState, user: &AuthUser, status: Option<&str>) -> i64 {
    let mut binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone())];
    let mut cond = "s.sekolah_id = $1".to_string();
    if let Some(rombel) = user.scoped_rombel() {
        binds.push(BV::S(rombel));
        cond += &format!(" AND s.rombel_id = ${}", binds.len());
    }
    if let Some(stt) = status {
        binds.push(BV::S(stt.to_string()));
        cond += &format!(" AND s.status = ${}", binds.len());
    }
    let sql = format!("SELECT COUNT(*) AS c FROM siswa s WHERE {}", cond);
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0)
}

fn fill_persen(items: &mut [StatItem]) {
    let max = items.iter().map(|i| i.jumlah).max().unwrap_or(0);
    for i in items.iter_mut() {
        i.persen = if max > 0 { (i.jumlah * 100) / max } else { 0 };
    }
}

pub async fn dashboard(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let shell = shell_for(&st.db, &user, "Dashboard", flash_of(&params)).await;
    let total_semua = count_filtered(&st, &user, None).await;
    let total_aktif = count_filtered(&st, &user, Some("Aktif")).await;

    // Statistik per jurusan
    let (sql_j, binds_j): (String, Vec<BV>) = if let Some(rombel) = user.scoped_rombel() {
        (
            "SELECT j.nama AS label, COUNT(s.id) AS c FROM siswa s \
             JOIN jurusan j ON j.id = s.jurusan_id \
             WHERE s.sekolah_id = $1 AND s.rombel_id = $2 \
             GROUP BY j.nama ORDER BY c DESC"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone()), BV::S(rombel)],
        )
    } else {
        (
            "SELECT j.nama AS label, COUNT(s.id) AS c FROM siswa s \
             JOIN jurusan j ON j.id = s.jurusan_id \
             WHERE s.sekolah_id = $1 GROUP BY j.nama ORDER BY c DESC"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone())],
        )
    };
    let rows_j = sqlx::query(&st.db.q(&sql_j))
        .with_args(&binds_j)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let mut stat_jurusan: Vec<StatItem> = rows_j
        .iter()
        .map(|r| StatItem {
            label: crate::db::col_s(r, "label"),
            jumlah: col_i(r, "c"),
            persen: 0,
        })
        .collect();
    fill_persen(&mut stat_jurusan);

    let (sql_s, binds_s): (String, Vec<BV>) = if let Some(rombel) = user.scoped_rombel() {
        (
            "SELECT status AS label, COUNT(*) AS c FROM siswa s \
             WHERE s.sekolah_id = $1 AND s.rombel_id = $2 \
             GROUP BY status ORDER BY c DESC"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone()), BV::S(rombel)],
        )
    } else {
        (
            "SELECT status AS label, COUNT(*) AS c FROM siswa s \
             WHERE s.sekolah_id = $1 GROUP BY status ORDER BY c DESC"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone())],
        )
    };
    let rows_s = sqlx::query(&st.db.q(&sql_s))
        .with_args(&binds_s)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let stat_status: Vec<StatItem> = rows_s
        .iter()
        .map(|r| StatItem {
            label: crate::db::col_s(r, "label"),
            jumlah: col_i(r, "c"),
            persen: 0,
        })
        .collect();

    // Tren per tahun masuk (angkatan) — untuk grafik batang Kepsek/Waka.
    let (sql_t, binds_t): (String, Vec<BV>) = if let Some(rombel) = user.scoped_rombel() {
        (
            "SELECT CAST(tahun_masuk AS TEXT) AS label, COUNT(*) AS c FROM siswa s \
             WHERE s.sekolah_id = $1 AND s.rombel_id = $2 \
             GROUP BY tahun_masuk ORDER BY tahun_masuk"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone()), BV::S(rombel)],
        )
    } else {
        (
            "SELECT CAST(tahun_masuk AS TEXT) AS label, COUNT(*) AS c FROM siswa s \
             WHERE s.sekolah_id = $1 GROUP BY tahun_masuk ORDER BY tahun_masuk"
                .to_string(),
            vec![BV::S(user.sekolah_id.clone())],
        )
    };
    let rows_t = sqlx::query(&st.db.q(&sql_t))
        .with_args(&binds_t)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let mut tren_angkatan: Vec<StatItem> = rows_t
        .iter()
        .map(|r| StatItem {
            label: crate::db::col_s(r, "label"),
            jumlah: col_i(r, "c"),
            persen: 0,
        })
        .collect();
    fill_persen(&mut tren_angkatan);

    let rows_a = sqlx::query(&st.db.q(
        "SELECT * FROM audit_log WHERE sekolah_id = $1 ORDER BY created_at DESC LIMIT 10",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let recent_audit: Vec<AuditRow> = rows_a.iter().map(AuditRow::from_row).collect();

    let total_jurusan = stat_jurusan.len() as i64;
    html_response(DashboardTemplate {
        shell,
        total_aktif,
        total_semua,
        total_jurusan,
        stat_jurusan,
        stat_status,
        tren_angkatan,
        recent_audit,
    })
}

pub async fn profil_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT totp_enabled, totp_pending FROM users WHERE id = $1",
    ))
    .bind(&user.user_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let (tfa_enabled, pending) = rows
        .into_iter()
        .next()
        .map(|r| {
            (
                col_i(&r, "totp_enabled") != 0,
                crate::db::col_so(&r, "totp_pending"),
            )
        })
        .unwrap_or((false, None));
    let otpauth_url = pending
        .as_ref()
        .map(|sec| crate::totp::otpauth_url("Buku Induk SMK", &user.username, sec))
        .unwrap_or_default();
    html_response(ProfilTemplate {
        shell: shell_for(&st.db, &user, "Profil Saya", flash_of(&params)).await,
        error: err_of(&params),
        sukses: None,
        tfa_enabled,
        tfa_pending_secret: pending,
        tfa_otpauth_url: otpauth_url,
    })
}

pub async fn manifest() -> Response {
    let body = serde_json::json!({
        "name": "Buku Induk Siswa SMK",
        "short_name": "Buku Induk",
        "description": "Sistem Informasi Buku Induk Siswa SMK",
        "start_url": "/dashboard",
        "scope": "/",
        "display": "standalone",
        "background_color": "#0e3a3b",
        "theme_color": "#0e3a3b",
        "icons": [
            { "src": "/static/icon.svg", "sizes": "any", "type": "image/svg+xml" }
        ]
    })
    .to_string();
    let mut resp = axum::response::Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/manifest+json"),
    );
    resp
}

pub async fn service_worker() -> Response {
    let body = r#"
const CACHE = 'buku-induk-v2';
self.addEventListener('install', (e) => { self.skipWaiting(); });
self.addEventListener('activate', (e) => {
  e.waitUntil(
    caches.keys().then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => clients.claim())
  );
});
self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  // Aset statis: cache-first dengan pembaruan latar belakang.
  if (url.pathname.startsWith('/static/')) {
    e.respondWith(
      caches.match(e.request).then((cached) =>
        fetch(e.request).then((res) => {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(e.request, copy));
          return res;
        }).catch(() => cached)
      )
    );
  }
  // Navigasi halaman selain itu selalu jaringan (data selalu mutakhir);
  // antrean kirim offline ditangani halaman absensi/nilai.
});
"#;
    let mut resp = axum::response::Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/javascript; charset=utf-8"),
    );
    resp
}

pub async fn icon_svg() -> Response {
    let body = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" rx="96" fill="#12805c"/><text x="256" y="325" font-family="Arial, sans-serif" font-size="210" font-weight="bold" fill="#ffffff" text-anchor="middle">BI</text></svg>"##;
    let mut resp = axum::response::Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml"),
    );
    resp
}

#[derive(Deserialize)]
pub struct ProfilForm {
    #[serde(default)]
    pub password_lama: String,
    #[serde(default)]
    pub password_baru: String,
    #[serde(default)]
    pub ulangi: String,
}

pub async fn profil_submit(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<ProfilForm>,
) -> Response {
    if f.password_baru.len() < 6 {
        return redirect_to("/profil?err=Password+baru+minimal+6+karakter");
    }
    if f.password_baru != f.ulangi {
        return redirect_to("/profil?err=Konfirmasi+password+tidak+sama");
    }
    let rows = sqlx::query(&st.db.q("SELECT password_hash FROM users WHERE id = $1"))
        .bind(&user.user_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let stored = rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "password_hash"))
        .unwrap_or_default();
    if !verify_password(&f.password_lama, &stored) {
        return redirect_to("/profil?err=Password+lama+salah");
    }
    match hash_password(&f.password_baru) {
        Ok(h) => {
            let _ = sqlx::query(&st.db.q("UPDATE users SET password_hash = $1 WHERE id = $2"))
                .bind(&h)
                .bind(&user.user_id)
                .execute(&st.db.pool)
                .await;
            audit(
                &st.db,
                &user.sekolah_id,
                &user.user_id,
                &user.nama,
                "ubah_password",
                "user",
                &user.user_id,
                "Mengganti password sendiri",
            )
            .await;
            redirect_to("/profil?msg=Password+berhasil+diubah")
        }
        Err(_) => redirect_to("/profil?err=Gagal+memproses+password"),
    }
}

pub async fn audit_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !user.can_audit() {
        return super::err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki akses ke halaman ini.");
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM audit_log WHERE sekolah_id = $1 ORDER BY created_at DESC LIMIT 200",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    html_response(crate::views::AuditTemplate {
        shell: shell_for(&st.db, &user, "Audit Log", None).await,
        rows: rows.iter().map(AuditRow::from_row).collect(),
    })
}
