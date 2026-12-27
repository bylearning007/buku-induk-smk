use super::{flash_of, html_response, non_empty, redirect_to};
use crate::auth::{hash_password, AuthUser};
use crate::db::{audit, col_i, new_id, now_str};
use crate::views::{Opt, PenggunaTemplate, Shell, shell_for, UserView};
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    super::err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !user.can_pengguna() {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT u.id, u.nama, u.username, u.role, u.aktif, u.rombel_id, u.created_at, r.nama AS rombel_nama, s.nama AS siswa_nama_col \
         FROM users u LEFT JOIN rombel r ON r.id = u.rombel_id \
         LEFT JOIN siswa s ON s.id = u.siswa_id \
         WHERE u.sekolah_id = $1 ORDER BY u.nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let users: Vec<UserView> = rows
        .iter()
        .map(|r| {
            let aktif = col_i(r, "aktif") != 0;
            UserView {
                id: crate::db::col_s(r, "id"),
                nama: crate::db::col_s(r, "nama"),
                username: crate::db::col_s(r, "username"),
                role_label: UserView::role_label(&crate::db::col_s(r, "role")),
                aktif_label: if aktif { "Aktif" } else { "Nonaktif" }.to_string(),
                aktif_class: if aktif { "badge-green" } else { "badge-gray" }.to_string(),
                rombel_nama: crate::db::col_so(r, "rombel_nama").unwrap_or_default(),
                siswa_nama: crate::db::col_so(r, "siswa_nama_col").unwrap_or_default(),
                created_at: crate::db::col_s(r, "created_at"),
            }
        })
        .collect();

    let rrows = sqlx::query(&st.db.q(
        "SELECT r.id AS id, (ta.nama || ' - ' || j.kode || ' ' || r.nama) AS label \
         FROM rombel r JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         JOIN jurusan j ON j.id = r.jurusan_id WHERE r.sekolah_id = $1 ORDER BY r.tingkat, r.nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let rombel_list: Vec<Opt> = rrows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "label"),
        })
        .collect();

    let srows = sqlx::query(&st.db.q(
        "SELECT id, nama, nomor_induk FROM siswa WHERE sekolah_id = $1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let siswa_list: Vec<Opt> = srows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} ({})",
                crate::db::col_s(r, "nama"),
                crate::db::col_s(r, "nomor_induk")
            ),
        })
        .collect();

    html_response(PenggunaTemplate {
        shell: shell_for(&st.db, &user, "Manajemen Pengguna", flash_of(&params)).await,
        users,
        rombel_list,
        siswa_list,
        sukses: None,
        error: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PenggunaForm {
    pub nama: String,
    pub username: String,
    pub password: String,
    pub role: String,
    pub rombel_id: String,
    pub email: String,
    pub siswa_id: String,
}

const ROLES: [&str; 11] = [
    "tu", "kepsek", "wakasis", "wali_kelas", "guru_bk", "operator", "guru", "bendahara",
    "siswa", "orang_tua", "industri",
];

pub async fn create(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<PenggunaForm>,
) -> Response {
    if !user.can_pengguna() {
        return forbidden();
    }
    let username = f.username.trim().to_lowercase();
    if f.nama.trim().is_empty() || username.is_empty() {
        return redirect_to("/pengguna?msg=Nama+dan+username+wajib+diisi");
    }
    if f.password.len() < 6 {
        return redirect_to("/pengguna?msg=Password+minimal+6+karakter");
    }
    if !ROLES.contains(&f.role.trim()) {
        return redirect_to("/pengguna?msg=Role+tidak+valid");
    }
    let dup = sqlx::query(&st.db.q("SELECT COUNT(*) AS c FROM users WHERE username = $1"))
        .bind(&username)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return redirect_to("/pengguna?msg=Username+sudah+digunakan");
    }
    let hash = match hash_password(&f.password) {
        Ok(h) => h,
        Err(_) => return redirect_to("/pengguna?msg=Gagal+memproses+password"),
    };
    let rombel_id = if f.role.trim() == "wali_kelas" {
        non_empty(&f.rombel_id)
    } else {
        None
    };
    let siswa_link = if matches!(f.role.trim(), "siswa" | "orang_tua") {
        non_empty(&f.siswa_id)
    } else {
        None
    };
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO users (id, sekolah_id, nama, username, password_hash, role, aktif, rombel_id, created_at, email, siswa_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .bind(&username)
    .bind(&hash)
    .bind(f.role.trim())
    .bind(1)
    .bind(rombel_id)
    .bind(now_str())
    .bind(non_empty(&f.email))
    .bind(siswa_link)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_pengguna", "user", &id, &format!("{} ({})", f.nama.trim(), username)).await;
    redirect_to("/pengguna?msg=Pengguna+ditambahkan")
}

pub async fn toggle_status(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !user.can_pengguna() {
        return forbidden();
    }
    if id == user.user_id {
        return redirect_to("/pengguna?msg=Tidak+bisa+menonaktifkan+akun+sendiri");
    }
    let rows = sqlx::query(&st.db.q("SELECT aktif FROM users WHERE id = $1 AND sekolah_id = $2"))
        .bind(&id)
        .bind(&user.sekolah_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let cur = rows.into_iter().next().map(|r| col_i(&r, "aktif")).unwrap_or(1);
    let next = if cur != 0 { 0 } else { 1 };
    let _ = sqlx::query(&st.db.q("UPDATE users SET aktif = $1 WHERE id = $2 AND sekolah_id = $3"))
        .bind(next)
        .bind(&id)
        .bind(&user.sekolah_id)
        .execute(&st.db.pool)
        .await;
    if next == 0 {
        let _ = sqlx::query(&st.db.q("DELETE FROM sessions WHERE user_id = $1"))
            .bind(&id)
            .execute(&st.db.pool)
            .await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "status_pengguna", "user", &id, &format!("Aktif diubah menjadi {}", next)).await;
    redirect_to("/pengguna?msg=Status+pengguna+diperbarui")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ResetForm {
    pub password_baru: String,
}

pub async fn reset_password(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<ResetForm>,
) -> Response {
    if !user.can_pengguna() {
        return forbidden();
    }
    if f.password_baru.len() < 6 {
        return redirect_to("/pengguna?msg=Password+reset+minimal+6+karakter");
    }
    let hash = match hash_password(&f.password_baru) {
        Ok(h) => h,
        Err(_) => return redirect_to("/pengguna?msg=Gagal+memproses+password"),
    };
    let _ = sqlx::query(&st.db.q(
        "UPDATE users SET password_hash = $1 WHERE id = $2 AND sekolah_id = $3",
    ))
    .bind(&hash)
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "reset_password", "user", &id, "TU me-reset password pengguna").await;
    redirect_to("/pengguna?msg=Password+pengguna+direset")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TambahAnakForm {
    pub siswa_id: String,
}

/// Men tautkan siswa tambahan ke akun orang tua (Fase 5).
pub async fn tambah_anak(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<TambahAnakForm>,
) -> Response {
    if !user.can_pengguna() {
        return forbidden();
    }
    let siswa_id = f.siswa_id.trim().to_string();
    if siswa_id.is_empty() {
        return redirect_to("/pengguna?msg=Pilih+siswa+terlebih+dahulu");
    }
    let urows = sqlx::query(&st.db.q(
        "SELECT role FROM users WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let role = urows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "role"))
        .unwrap_or_default();
    if role != "orang_tua" {
        return redirect_to("/pengguna?msg=Tambah+anak+hanya+untuk+akun+orang+tua");
    }
    let exists = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM relasi_orang_tua WHERE user_id = $1 AND siswa_id = $2",
    ))
    .bind(&id)
    .bind(&siswa_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if exists.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) == 0 {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO relasi_orang_tua (id, user_id, siswa_id, created_at) VALUES ($1,$2,$3,$4)",
        ))
        .bind(new_id())
        .bind(&id)
        .bind(&siswa_id)
        .bind(now_str())
        .execute(&st.db.pool)
        .await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_anak_ortu", "user", &id, &siswa_id).await;
    redirect_to("/pengguna?msg=Anak+ditambahkan+ke+akun+orang+tua")
}
