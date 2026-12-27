use crate::db::{now_str, Db};
use crate::AppState;
use argon2::password_hash::{SaltString, PasswordHash};
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use axum::http::{HeaderMap, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use sqlx::Row;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user_id: String,
    pub sekolah_id: String,
    pub nama: String,
    pub username: String,
    pub role: String,
    pub rombel_id: Option<String>,
    pub siswa_id: Option<String>,
}

impl AuthUser {
    pub fn is_tu(&self) -> bool {
        self.role == "tu"
    }
    pub fn is_kepsek(&self) -> bool {
        self.role == "kepsek"
    }
    pub fn is_wakasis(&self) -> bool {
        self.role == "wakasis"
    }
    pub fn is_wali(&self) -> bool {
        self.role == "wali_kelas"
    }
    pub fn is_bk(&self) -> bool {
        self.role == "guru_bk"
    }
    pub fn is_operator(&self) -> bool {
        self.role == "operator"
    }
    /// Wali kelas hanya boleh melihat siswa rombelnya sendiri.
    pub fn scoped_rombel(&self) -> Option<String> {
        if self.is_wali() {
            self.rombel_id.clone()
        } else {
            None
        }
    }
    pub fn can_edit_biodata(&self) -> bool {
        self.is_tu()
    }
    pub fn can_master(&self) -> bool {
        self.is_tu() || self.is_operator()
    }
    pub fn can_pengguna(&self) -> bool {
        self.is_tu()
    }
    pub fn can_audit(&self) -> bool {
        self.is_tu() || self.is_kepsek()
    }
    pub fn can_unlock(&self) -> bool {
        self.is_tu() || self.is_kepsek()
    }
    pub fn role_label(&self) -> String {
        match self.role.as_str() {
            "tu" => "Tata Usaha".to_string(),
            "kepsek" => "Kepala Sekolah".to_string(),
            "wakasis" => "Wakasek Kesiswaan".to_string(),
            "wali_kelas" => "Wali Kelas".to_string(),
            "guru_bk" => "Guru BK".to_string(),
            "operator" => "Operator".to_string(),
            "guru" => "Guru Mapel".to_string(),
            "bendahara" => "Bendahara".to_string(),
            other => other.to_string(),
        }
    }
}

pub fn role_label_of(role: &str) -> String {
    match role {
        "tu" => "Tata Usaha".to_string(),
        "kepsek" => "Kepala Sekolah".to_string(),
        "wakasis" => "Wakasek Kesiswaan".to_string(),
        "wali_kelas" => "Wali Kelas".to_string(),
        "guru_bk" => "Guru BK".to_string(),
        "operator" => "Operator".to_string(),
        "guru" => "Guru Mapel".to_string(),
        "bendahara" => "Bendahara".to_string(),
        other => other.to_string(),
    }
}

pub fn hash_password(
    pw: &str,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut rng = rand::rngs::OsRng;
    let salt = SaltString::generate(&mut rng);
    let hash = Argon2::default().hash_password(pw.as_bytes(), &salt)?;
    Ok(hash.to_string())
}

pub fn verify_password(pw: &str, stored: &str) -> bool {
    if let Ok(parsed) = PasswordHash::new(stored) {
        Argon2::default()
            .verify_password(pw.as_bytes(), &parsed)
            .is_ok()
    } else {
        false
    }
}

pub fn token_from_headers(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get("cookie")?.to_str().ok()?;
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("session=") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

pub async fn user_from_token(db: &Db, token: &str) -> Option<AuthUser> {
    let rows = sqlx::query(&db.q(
        "SELECT u.id AS uid, u.sekolah_id AS sekolah_id, u.nama AS nama, u.username AS username, \
         u.role AS role, u.rombel_id AS rombel_id, u.siswa_id AS siswa_id, s.expires_at AS expires_at \
         FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token = $1 AND u.aktif = 1 AND (s.kind IS NULL OR s.kind = 'web')",
    ))
    .bind(token)
    .fetch_all(&db.pool)
    .await
    .ok()?;
    let row = rows.into_iter().next()?;
    let expires: String = row
        .try_get::<String, _>("expires_at")
        .unwrap_or_default();
    if expires < now_str() {
        let _ = sqlx::query(&db.q("DELETE FROM sessions WHERE token = $1"))
            .bind(token)
            .execute(&db.pool)
            .await;
        return None;
    }
    Some(AuthUser {
        user_id: row.try_get::<String, _>("uid").unwrap_or_default(),
        sekolah_id: row.try_get::<String, _>("sekolah_id").unwrap_or_default(),
        nama: row.try_get::<String, _>("nama").unwrap_or_default(),
        username: row.try_get::<String, _>("username").unwrap_or_default(),
        role: row.try_get::<String, _>("role").unwrap_or_default(),
        rombel_id: row
            .try_get::<Option<String>, _>("rombel_id")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty()),
        siswa_id: row
            .try_get::<Option<String>, _>("siswa_id")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty()),
    })
}

pub async fn auth_mw(
    axum::extract::State(st): axum::extract::State<Arc<AppState>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let token = token_from_headers(req.headers());
    let user = match token {
        Some(t) => user_from_token(&st.db, &t).await,
        None => None,
    };
    match user {
        Some(u) => {
            req.extensions_mut().insert(u);
            next.run(req).await
        }
        None => Redirect::to("/login").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::{hash_password, verify_password};

    #[test]
    fn argon2_roundtrip() {
        let h = hash_password("admin123").expect("hash");
        assert!(verify_password("admin123", &h));
        assert!(!verify_password("salah", &h));
    }
}
