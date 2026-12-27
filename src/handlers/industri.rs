use super::{err_response, flash_of, html_response, non_empty, redirect_to};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::Industri;
use crate::views::{shell_for, IndustriItem, IndustriTemplate};
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn can_manage(user: &AuthUser) -> bool {
    user.is_tu() || user.is_wakasis()
}

fn mou_warning(selesai: &str) -> bool {
    if selesai.is_empty() {
        return false;
    }
    let (Some(end), Some(today)) = (
        chrono::NaiveDate::parse_from_str(selesai, "%Y-%m-%d").ok(),
        chrono::NaiveDate::parse_from_str(&crate::db::today_str(), "%Y-%m-%d").ok(),
    ) else {
        return false;
    };
    end <= today + chrono::Duration::days(90)
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM industri_pkl WHERE sekolah_id = $1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<IndustriItem> = rows
        .iter()
        .map(|r| {
            let i = Industri::from_row(r);
            IndustriItem {
                id: i.id.clone(),
                nama: i.nama.clone(),
                alamat: i.alamat.clone(),
                kontak: i.kontak.clone(),
                penanggung_jawab: i.penanggung_jawab.clone(),
                mou_nomor: i.mou_nomor.clone(),
                mou_selesai: i.mou_selesai.clone(),
                mou_warning: mou_warning(&i.mou_selesai),
                aktif_label: if i.aktif { "Aktif" } else { "Tidak Aktif" }.to_string(),
            }
        })
        .collect();
    html_response(IndustriTemplate {
        shell: shell_for(&st.db, &user, "Mitra Industri PKL", flash_of(&params)).await,
        rows: items,
        can_manage: can_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct IndustriForm {
    pub nama: String,
    pub alamat: String,
    pub kontak: String,
    pub penanggung_jawab: String,
    pub mou_nomor: String,
    pub mou_mulai: String,
    pub mou_selesai: String,
}

pub async fn add(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<IndustriForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return redirect_to("/industri?msg=Nama+industri+wajib+diisi");
    }
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO industri_pkl (id, sekolah_id, nama, alamat, kontak, penanggung_jawab, mou_nomor, mou_mulai, mou_selesai, aktif, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .bind(non_empty(&f.alamat))
    .bind(non_empty(&f.kontak))
    .bind(non_empty(&f.penanggung_jawab))
    .bind(non_empty(&f.mou_nomor))
    .bind(non_empty(&f.mou_mulai))
    .bind(non_empty(&f.mou_selesai))
    .bind(1)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_industri", "industri", &id, f.nama.trim()).await;
    redirect_to("/industri?msg=Mitra+industri+ditambahkan")
}

pub async fn toggle(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT aktif FROM industri_pkl WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let cur = rows.into_iter().next().map(|r| col_i(&r, "aktif")).unwrap_or(1);
    let next = if cur != 0 { 0 } else { 1 };
    let _ = sqlx::query(&st.db.q(
        "UPDATE industri_pkl SET aktif = $1 WHERE id = $2 AND sekolah_id = $3",
    ))
    .bind(next)
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    redirect_to("/industri?msg=Status+industri+diperbarui")
}
