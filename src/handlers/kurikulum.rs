use super::{err_response, flash_of, html_response, non_empty, parse_opt_i64, redirect_to, BindAll, BV};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id};
use crate::models::{tingkat_nama, Mapel};
use crate::views::{shell_for, KurikulumTemplate, MapelView, Opt};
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
    user.is_tu() || user.is_operator()
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let f_jurusan = params.get("jurusan").cloned().unwrap_or_default();
    let f_tingkat = params.get("tingkat").cloned().unwrap_or_default();
    let mut binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone())];
    let mut conds: Vec<String> = vec!["m.sekolah_id = $1".to_string()];
    if !f_jurusan.is_empty() {
        binds.push(BV::S(f_jurusan.clone()));
        conds.push(format!("m.jurusan_id = ${}", binds.len()));
    }
    if let Some(t) = parse_opt_i64(&f_tingkat) {
        binds.push(BV::I(t));
        conds.push(format!("m.tingkat = ${}", binds.len()));
    }
    let sql = format!(
        "SELECT m.*, j.nama AS jurusan_nama FROM mapel m LEFT JOIN jurusan j ON j.id = m.jurusan_id \
         WHERE {} ORDER BY m.kelompok, m.nama",
        conds.join(" AND ")
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let items: Vec<MapelView> = rows
        .iter()
        .map(|r| {
            let m = Mapel::from_row(r);
            MapelView {
                id: m.id.clone(),
                kode: m.kode.clone(),
                nama: m.nama.clone(),
                kelompok: m.kelompok.clone(),
                kurikulum: m.kurikulum.clone(),
                fase: m.fase.clone(),
                jurusan_nama: if m.jurusan_nama.is_empty() {
                    "Semua Jurusan".to_string()
                } else {
                    m.jurusan_nama.clone()
                },
                tingkat_label: m
                    .tingkat
                    .map(tingkat_nama)
                    .unwrap_or_else(|| "Semua".to_string()),
            }
        })
        .collect();

    let jrows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jurusan_options: Vec<Opt> = jrows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} - {}",
                crate::db::col_s(r, "kode"),
                crate::db::col_s(r, "nama")
            ),
        })
        .collect();

    html_response(KurikulumTemplate {
        shell: shell_for(&st.db, &user, "Struktur Kurikulum", flash_of(&params)).await,
        rows: items,
        jurusan_options,
        can_manage: can_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MapelForm {
    pub kode: String,
    pub nama: String,
    pub kelompok: String,
    pub kurikulum: String,
    pub fase: String,
    pub jurusan_id: String,
    pub tingkat: String,
}

pub async fn add_mapel(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<MapelForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return redirect_to("/kurikulum?msg=Nama+mata+pelajaran+wajib+diisi");
    }
    let tingkat = parse_opt_i64(&f.tingkat);
    if let Some(t) = tingkat {
        if !(10..=12).contains(&t) {
            return redirect_to("/kurikulum?msg=Tingkat+harus+10,+11,+atau+12");
        }
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO mapel (id, sekolah_id, kode, nama, kelompok, kurikulum, fase, jurusan_id, tingkat) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(non_empty(&f.kode).map(|k| k.to_uppercase()))
    .bind(f.nama.trim())
    .bind(non_empty(&f.kelompok).unwrap_or_else(|| "A".to_string()))
    .bind(non_empty(&f.kurikulum).unwrap_or_else(|| "Merdeka".to_string()))
    .bind(non_empty(&f.fase).unwrap_or_else(|| "E/F".to_string()))
    .bind(non_empty(&f.jurusan_id))
    .bind(tingkat)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_mapel", "mapel", "", f.nama.trim()).await;
    redirect_to("/kurikulum?msg=Mata+pelajaran+ditambahkan")
}

pub async fn delete_mapel(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    // Tolak bila masih dipakai penugasan/jadwal/nilai.
    let mut used = 0i64;
    for table in ["penugasan_mengajar", "jadwal_pelajaran", "nilai"] {
        let sql = format!("SELECT COUNT(*) AS c FROM {} WHERE mapel_id = $1", table);
        let rows = sqlx::query(&st.db.q(&sql))
            .bind(&id)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
        used += rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    }
    if used > 0 {
        return redirect_to("/kurikulum?msg=Mata+pelajaran+masih+dipakai+(penugasan/jadwal/nilai)+sehingga+tidak+dapat+dihapus");
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM mapel WHERE id = $1 AND sekolah_id = $2"))
        .bind(&id)
        .bind(&user.sekolah_id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_mapel", "mapel", &id, "Menghapus mata pelajaran").await;
    redirect_to("/kurikulum?msg=Mata+pelajaran+dihapus")
}
