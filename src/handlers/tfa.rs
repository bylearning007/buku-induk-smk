use super::{err_of, html_response, redirect_to, BindAll};
use crate::auth::{verify_password, AuthUser};
use crate::db::{audit, col_i, col_io, col_s, new_id, now_str};
use crate::views::Login2faTemplate;
use crate::AppState;
use axum::extract::{Extension, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::Response;
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookie = headers.get("cookie")?.to_str().ok()?;
    let prefix = format!("{}=", name);
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix(&prefix) {
            return Some(rest.trim().to_string());
        }
    }
    None
}

fn set_cookie(resp: &mut Response, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        // append (bukan insert) agar cookie sesi dan penghapus preauth sama-sama terkirim.
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
}

struct PreauthRow {
    token: String,
    user_id: String,
    sekolah_id: String,
    nama: String,
    username: String,
    secret: String,
    last_step: i64,
    expires_at: String,
}

async fn load_preauth(st: &AppState, headers: &HeaderMap) -> Option<PreauthRow> {
    let token = cookie_value(headers, "preauth")?;
    let rows = sqlx::query(&st.db.q(
        "SELECT s.token AS token, u.id AS uid, u.sekolah_id AS sekolah_id, u.nama AS nama, \
         u.username AS username, u.totp_secret AS totp_secret, u.totp_last_step AS totp_last_step, \
         s.expires_at AS expires_at \
         FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token = $1 AND s.kind = 'preauth' AND u.aktif = 1",
    ))
    .bind(&token)
    .fetch_all(&st.db.pool)
    .await
    .ok()?;
    let r = rows.into_iter().next()?;
    Some(PreauthRow {
        token: col_s(&r, "token"),
        user_id: col_s(&r, "uid"),
        sekolah_id: col_s(&r, "sekolah_id"),
        nama: col_s(&r, "nama"),
        username: col_s(&r, "username"),
        secret: col_s(&r, "totp_secret"),
        last_step: col_io(&r, "totp_last_step").unwrap_or(-1),
        expires_at: col_s(&r, "expires_at"),
    })
}

pub async fn login2fa_page(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    match load_preauth(&st, &headers).await {
        Some(p) if p.expires_at >= now_str() => html_response(Login2faTemplate {
            error: err_of(&params),
        }),
        _ => redirect_to("/login?err=Sesi+kode+verifikasi+berakhir.+Silakan+masuk+kembali."),
    }
}

#[derive(Deserialize)]
pub struct KodeForm {
    #[serde(default)]
    pub code: String,
}

pub async fn login2fa_submit(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Form(f): Form<KodeForm>,
) -> Response {
    let p = match load_preauth(&st, &headers).await {
        Some(v) => v,
        None => return redirect_to("/login?err=Sesi+kode+verifikasi+berakhir."),
    };
    if p.expires_at < now_str() {
        let _ = sqlx::query(&st.db.q("DELETE FROM sessions WHERE token = $1"))
            .bind(&p.token)
            .execute(&st.db.pool)
            .await;
        return redirect_to("/login?err=Sesi+kode+verifikasi+berakhir.");
    }
    let step = match crate::totp::verify(&p.secret, &f.code, crate::totp::now_unix(), p.last_step)
    {
        Some(s) => s,
        None => return redirect_to("/login/2fa?err=Kode+verifikasi+salah+atau+kedaluwarsa."),
    };
    let _ = sqlx::query(&st.db.q("UPDATE users SET totp_last_step = $1 WHERE id = $2"))
        .bind(step)
        .bind(&p.user_id)
        .execute(&st.db.pool)
        .await;
    let _ = sqlx::query(&st.db.q("DELETE FROM sessions WHERE token = $1"))
        .bind(&p.token)
        .execute(&st.db.pool)
        .await;
    let token = new_id();
    let expires = (chrono::Utc::now() + chrono::Duration::days(7))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO sessions (token, user_id, sekolah_id, expires_at, created_at, kind) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(&token)
    .bind(&p.user_id)
    .bind(&p.sekolah_id)
    .bind(&expires)
    .bind(now_str())
    .bind("web")
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &p.sekolah_id, &p.user_id, &p.nama, "login", "user", &p.user_id, "Masuk dengan verifikasi 2FA").await;
    let mut resp = redirect_to("/dashboard");
    set_cookie(&mut resp, &format!("session={}; HttpOnly; Path=/; SameSite=Lax; Max-Age=604800", token));
    set_cookie(&mut resp, "preauth=; HttpOnly; Path=/; SameSite=Lax; Max-Age=0");
    resp
}

// --- Pengaturan 2FA dari profil ---

pub async fn profil_2fa_mulai(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    let secret = crate::totp::generate_secret();
    let _ = sqlx::query(&st.db.q(
        "UPDATE users SET totp_pending = $1 WHERE id = $2",
    ))
    .bind(&secret)
    .bind(&user.user_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "2fa_mulai", "user", &user.user_id, "Memulai aktivasi 2FA").await;
    redirect_to("/profil?msg=Rahasia+2FA+dibuat.+Tambahkan+ke+aplikator+autentikasi+lalu+masukkan+kode+untuk+mengaktifkan.")
}

pub async fn profil_2fa_aktifkan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<KodeForm>,
) -> Response {
    let rows = sqlx::query(&st.db.q("SELECT totp_pending FROM users WHERE id = $1"))
        .bind(&user.user_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let pending = rows
        .into_iter()
        .next()
        .and_then(|r| crate::db::col_so(&r, "totp_pending"));
    let secret = match pending {
        Some(s) => s,
        None => return redirect_to("/profil?err=Belum+ada+rahasia+2FA+yang+dibuat."),
    };
    let step = match crate::totp::verify(&secret, &f.code, crate::totp::now_unix(), -1) {
        Some(s) => s,
        None => return redirect_to("/profil?err=Kode+aktivasi+salah."),
    };
    let binds = vec![
        crate::handlers::BV::O(Some(secret.clone())),
        crate::handlers::BV::I(step),
        crate::handlers::BV::S(user.user_id.clone()),
    ];
    let _ = sqlx::query(&st.db.q(
        "UPDATE users SET totp_secret = $1, totp_last_step = $2, totp_enabled = 1, totp_pending = NULL WHERE id = $3",
    ))
    .with_args(&binds)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "2fa_aktif", "user", &user.user_id, "Verifikasi dua langkah diaktifkan").await;
    redirect_to("/profil?msg=Verifikasi+dua+langkah+berhasil+diaktifkan.")
}

#[derive(Deserialize)]
pub struct NonaktifForm {
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub code: String,
}

pub async fn profil_2fa_nonaktifkan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<NonaktifForm>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT password_hash, totp_secret, totp_last_step, totp_enabled FROM users WHERE id = $1",
    ))
    .bind(&user.user_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let row = match rows.into_iter().next() {
        Some(r) => r,
        None => return redirect_to("/profil?err=Pengguna+tidak+ditemukan."),
    };
    if col_i(&row, "totp_enabled") == 0 {
        return redirect_to("/profil?err=2FA+belum+aktif.");
    }
    if !verify_password(&f.password, &col_s(&row, "password_hash")) {
        return redirect_to("/profil?err=Password+salah.");
    }
    let secret = col_s(&row, "totp_secret");
    let last = col_io(&row, "totp_last_step").unwrap_or(-1);
    if crate::totp::verify(&secret, &f.code, crate::totp::now_unix(), last).is_none() {
        return redirect_to("/profil?err=Kode+verifikasi+salah.");
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE users SET totp_enabled = 0, totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL WHERE id = $1",
    ))
    .bind(&user.user_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "2fa_nonaktif", "user", &user.user_id, "Verifikasi dua langkah dinonaktifkan").await;
    redirect_to("/profil?msg=Verifikasi+dua+langkah+dinonaktifkan.")
}
