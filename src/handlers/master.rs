use super::{flash_of, html_response, non_empty, redirect_to};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id};
use crate::models::{tingkat_nama, Jurusan, Rombel, TahunAjaran};
use crate::views::{shell_for, MasterTemplate, Opt, RombelView, Shell};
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
    if !user.can_master() {
        return forbidden();
    }
    let sekolah = user.sekolah_id.clone();
    let trows = sqlx::query(&st.db.q(
        "SELECT * FROM tahun_ajaran WHERE sekolah_id = $1 ORDER BY nama DESC",
    ))
    .bind(&sekolah)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tahun_list: Vec<TahunAjaran> = trows.iter().map(TahunAjaran::from_row).collect();

    let jrows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(&sekolah)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jurusan_list: Vec<Jurusan> = jrows.iter().map(Jurusan::from_row).collect();

    let rrows = sqlx::query(&st.db.q(
        "SELECT r.*, ta.nama AS tahun_ajaran_nama, j.nama AS jurusan_nama_col \
         FROM rombel r \
         JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         JOIN jurusan j ON j.id = r.jurusan_id \
         WHERE r.sekolah_id = $1 ORDER BY ta.nama DESC, r.tingkat, j.kode, r.nama",
    ))
    .bind(&sekolah)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let rombel_list: Vec<RombelView> = rrows
        .iter()
        .map(|r| {
            let rb = Rombel::from_row(r);
            RombelView {
                id: rb.id.clone(),
                nama: rb.nama.clone(),
                tingkat_label: tingkat_nama(rb.tingkat),
                jurusan_nama: crate::db::col_s(r, "jurusan_nama_col"),
                ta_nama: crate::db::col_s(r, "tahun_ajaran_nama"),
                wali_nama: rb.wali_nama.clone(),
                ruang: rb.ruang.clone(),
            }
        })
        .collect();

    html_response(MasterTemplate {
        shell: shell_for(&st.db, &user, "Master Data", flash_of(&params)).await,
        ta_options: tahun_list
            .iter()
            .map(|t| Opt { id: t.id.clone(), label: t.nama.clone() })
            .collect(),
        jur_options: jurusan_list
            .iter()
            .map(|j| Opt {
                id: j.id.clone(),
                label: format!("{} - {}", j.kode, j.nama),
            })
            .collect(),
        tahun_list,
        jurusan_list,
        rombel_list,
        sukses: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TahunForm {
    pub nama: String,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
}

pub async fn add_tahun_ajaran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<TahunForm>,
) -> Response {
    if !user.can_master() {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return redirect_to("/master?msg=Nama+tahun+ajaran+wajib+diisi");
    }
    let count_rows = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM tahun_ajaran WHERE sekolah_id = $1",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let is_first = count_rows
        .into_iter()
        .next()
        .map(|r| col_i(&r, "c"))
        .unwrap_or(0)
        == 0;
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO tahun_ajaran (id, sekolah_id, nama, aktif, tanggal_mulai, tanggal_selesai) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .bind(if is_first { 1 } else { 0 })
    .bind(non_empty(&f.tanggal_mulai))
    .bind(non_empty(&f.tanggal_selesai))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_tahun_ajaran", "tahun_ajaran", "", f.nama.trim()).await;
    redirect_to("/master?msg=Tahun+ajaran+ditambahkan")
}

pub async fn aktifkan_tahun_ajaran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !user.can_master() {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE tahun_ajaran SET aktif = 0 WHERE sekolah_id = $1",
    ))
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE tahun_ajaran SET aktif = 1 WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "aktifkan_tahun_ajaran", "tahun_ajaran", &id, "Mengaktifkan tahun ajaran").await;
    redirect_to("/master?msg=Tahun+ajaran+diaktifkan")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JurusanForm {
    pub kode: String,
    pub nama: String,
    pub kaprog_nama: String,
}

pub async fn add_jurusan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<JurusanForm>,
) -> Response {
    if !user.can_master() {
        return forbidden();
    }
    let kode = f.kode.trim().to_uppercase();
    if kode.is_empty() || f.nama.trim().is_empty() {
        return redirect_to("/master?msg=Kode+dan+nama+jurusan+wajib+diisi");
    }
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM jurusan WHERE sekolah_id = $1 AND kode = $2",
    ))
    .bind(&user.sekolah_id)
    .bind(&kode)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return redirect_to("/master?msg=Kode+jurusan+sudah+ada");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO jurusan (id, sekolah_id, kode, nama, kaprog_nama) VALUES ($1,$2,$3,$4,$5)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&kode)
    .bind(f.nama.trim())
    .bind(non_empty(&f.kaprog_nama))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_jurusan", "jurusan", "", &kode).await;
    redirect_to("/master?msg=Jurusan+ditambahkan")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RombelForm {
    pub tahun_ajaran_id: String,
    pub jurusan_id: String,
    pub nama: String,
    pub tingkat: String,
    pub wali_nama: String,
    pub ruang: String,
}

pub async fn add_rombel(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<RombelForm>,
) -> Response {
    if !user.can_master() {
        return forbidden();
    }
    let tingkat: i64 = f.tingkat.trim().parse().unwrap_or(0);
    if f.nama.trim().is_empty() || !(10..=12).contains(&tingkat) || f.jurusan_id.trim().is_empty() || f.tahun_ajaran_id.trim().is_empty() {
        return redirect_to("/master?msg=Rombel+tidak+valid+(nama,+tingkat,+jurusan,+tahun+ajaran+wajib+benar)");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO rombel (id, sekolah_id, tahun_ajaran_id, jurusan_id, nama, tingkat, wali_nama, wali_user_id, ruang) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(f.tahun_ajaran_id.trim())
    .bind(f.jurusan_id.trim())
    .bind(f.nama.trim())
    .bind(tingkat)
    .bind(non_empty(&f.wali_nama))
    .bind(Option::<String>::None)
    .bind(non_empty(&f.ruang))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_rombel", "rombel", "", f.nama.trim()).await;
    redirect_to("/master?msg=Rombel+ditambahkan")
}
