use super::{
    can_view_siswa, err_response, flash_of, html_response, load_siswa, redirect_to, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{tingkat_nama, Siswa, SISWA_SELECT};
use crate::views::{
    shell_for, BkSiswaItem, BkTemplate, KelasSayaSiswa, KelasSayaTemplate,
};
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use super::BindAll;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn detail_redirect(id: &str, msg: &str) -> Response {
    redirect_to(&format!("/siswa/{}?msg={}", id, msg.replace(' ', "+")))
}

// ---------- Portal Wali Kelas ----------

pub async fn kelas_saya(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !user.is_wali() {
        return forbidden();
    }
    let rombel_id = match &user.rombel_id {
        Some(r) => r.clone(),
        None => {
            return err_response(
                StatusCode::FORBIDDEN,
                "Akun wali kelas Anda belum ditetapkan ke rombel. Hubungi Tata Usaha melalui menu Pengguna.",
            )
        }
    };
    let rrows = sqlx::query(&st.db.q(
        "SELECT r.*, ta.nama AS tahun_ajaran_nama FROM rombel r \
         LEFT JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         WHERE r.id = $1 AND r.sekolah_id = $2",
    ))
    .bind(&rombel_id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let (rombel_nama, tingkat_label, ta_nama) = rrows
        .into_iter()
        .next()
        .map(|r| {
            (
                crate::db::col_s(&r, "nama"),
                tingkat_nama(col_i(&r, "tingkat")),
                crate::db::col_s(&r, "tahun_ajaran_nama"),
            )
        })
        .unwrap_or_default();

    let binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(rombel_id.clone()),
    ];
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND s.rombel_id = $2 ORDER BY s.nama",
        SISWA_SELECT
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let siswa: Vec<KelasSayaSiswa> = rows
        .iter()
        .map(|r| {
            let s = Siswa::from_row(r);
            KelasSayaSiswa {
                id: s.id.clone(),
                nomor_induk: s.nomor_induk.clone(),
                nisn: s.nisn.clone(),
                nama: s.nama.clone(),
                status: s.status.clone(),
                status_class: crate::views::status_class(&s.status),
            }
        })
        .collect();

    html_response(KelasSayaTemplate {
        shell: shell_for(&st.db, &user, "Kelas Saya", flash_of(&params)).await,
        rombel_nama,
        tingkat_label,
        ta_nama,
        siswa,
    })
}

// ---------- Dashboard BK ----------

fn bk_item(s: &Siswa, poin: i64) -> BkSiswaItem {
    BkSiswaItem {
        id: s.id.clone(),
        nama: s.nama.clone(),
        nomor_induk: s.nomor_induk.clone(),
        rombel_nama: s.rombel_nama.clone(),
        tingkat_label: s.tingkat_label(),
        status: s.status.clone(),
        poin,
    }
}

pub async fn bk_dashboard(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_bk() || user.is_kepsek()) {
        return forbidden();
    }
    let today = crate::db::today_str();
    let month_start = format!("{}-01", &today[..7]);
    let crows = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM pelanggaran p JOIN siswa s ON s.id = p.siswa_id \
         WHERE s.sekolah_id = $1 AND p.tanggal >= $2",
    ))
    .bind(&user.sekolah_id)
    .bind(&month_start)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let kasus_bulan_ini = crows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);

    let rrows = sqlx::query(&st.db.q(&format!(
        "{} JOIN (SELECT siswa_id, SUM(poin) AS tp FROM pelanggaran GROUP BY siswa_id) agg ON agg.siswa_id = s.id \
         WHERE s.sekolah_id = $1 AND agg.tp >= 20 ORDER BY agg.tp DESC LIMIT 50",
        SISWA_SELECT
    )))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let berisiko: Vec<BkSiswaItem> = rrows
        .iter()
        .map(|r| bk_item(&Siswa::from_row(r), col_i(r, "tp")))
        .collect();

    let drows = sqlx::query(&st.db.q(&format!(
        "{} WHERE s.sekolah_id = $1 AND s.status = 'Aktif' \
         AND NOT EXISTS (SELECT 1 FROM dokumen d WHERE d.siswa_id = s.id) \
         ORDER BY s.nama LIMIT 50",
        SISWA_SELECT
    )))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tanpa_dokumen: Vec<BkSiswaItem> = drows
        .iter()
        .map(|r| bk_item(&Siswa::from_row(r), 0))
        .collect();

    html_response(BkTemplate {
        shell: shell_for(&st.db, &user, "Dashboard BK", flash_of(&params)).await,
        kasus_bulan_ini,
        berisiko,
        tanpa_dokumen,
    })
}

// ---------- Catatan wali kelas ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CatatanForm {
    pub tanggal: String,
    pub catatan: String,
    pub kategori: String,
}

fn semester_of(tanggal: &str) -> &'static str {
    let month: u32 = tanggal.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(7);
    if month <= 6 {
        "Genap"
    } else {
        "Ganjil"
    }
}

pub async fn add_catatan_wali(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<CatatanForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    let wali_own = user.is_wali() && user.rombel_id.as_deref() == Some(s.rombel_id.as_str());
    if s.locked() || !(user.is_tu() || wali_own) {
        return forbidden();
    }
    if f.catatan.trim().is_empty() {
        return detail_redirect(&s.id, "Isi+catatan+tidak+boleh+kosong");
    }
    let tanggal = {
        let t = f.tanggal.trim().to_string();
        if t.is_empty() { crate::db::today_str() } else { t }
    };
    let tarows = sqlx::query(&st.db.q(
        "SELECT id FROM tahun_ajaran WHERE sekolah_id = $1 AND aktif = 1 LIMIT 1",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let ta_id = tarows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "id"))
        .filter(|x| !x.is_empty());
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO catatan_wali (id, siswa_id, sekolah_id, tahun_ajaran_id, semester, tanggal, catatan, oleh_user_id, oleh_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .bind(ta_id)
    .bind(semester_of(&tanggal))
    .bind(&tanggal)
    .bind(f.catatan.trim())
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_catatan_wali", "siswa", &s.id, "Catatan wali kelas semester").await;
    detail_redirect(&s.id, "Catatan wali kelas ditambahkan")
}

pub async fn delete_catatan_wali(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT siswa_id, oleh_user_id FROM catatan_wali WHERE id = $1",
    ))
    .bind(&id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let row = match rows.into_iter().next() {
        Some(r) => r,
        None => return err_response(StatusCode::NOT_FOUND, "Catatan tidak ditemukan."),
    };
    let sid = crate::db::col_s(&row, "siswa_id");
    let oleh = crate::db::col_s(&row, "oleh_user_id");
    let s = match load_siswa(&st.db, &user.sekolah_id, &sid).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if !(user.is_tu() || user.user_id == oleh) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM catatan_wali WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_catatan_wali", "siswa", &s.id, "Menghapus catatan wali").await;
    detail_redirect(&s.id, "Catatan wali dihapus")
}

// ---------- Catatan konseling BK (rahasia: hanya BK + Kepsek) ----------

pub async fn add_catatan_bk(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<CatatanForm>,
) -> Response {
    if !user.is_bk() {
        return forbidden();
    }
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if !can_view_siswa(&user, &s) && !user.is_bk() {
        return forbidden();
    }
    if f.catatan.trim().is_empty() {
        return detail_redirect(&s.id, "Isi+catatan+konseling+tidak+boleh+kosong");
    }
    let tanggal = {
        let t = f.tanggal.trim().to_string();
        if t.is_empty() { crate::db::today_str() } else { t }
    };
    let kategori = {
        let k = f.kategori.trim().to_string();
        if k.is_empty() { "Konseling".to_string() } else { k }
    };
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO catatan_bk (id, siswa_id, sekolah_id, tanggal, kategori, catatan, oleh_user_id, oleh_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .bind(&tanggal)
    .bind(&kategori)
    .bind(f.catatan.trim())
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    // Detail audit sengaja hanya kategori — isi konseling tidak masuk log umum.
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_catatan_bk", "siswa", &s.id, &format!("Konseling kategori {}", kategori)).await;
    detail_redirect(&s.id, "Catatan konseling BK disimpan (rahasia)")
}

pub async fn delete_catatan_bk(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !user.is_bk() {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q("SELECT siswa_id FROM catatan_bk WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let sid = match rows.into_iter().next() {
        Some(r) => crate::db::col_s(&r, "siswa_id"),
        None => return err_response(StatusCode::NOT_FOUND, "Catatan tidak ditemukan."),
    };
    let _ = sqlx::query(&st.db.q("DELETE FROM catatan_bk WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_catatan_bk", "siswa", &sid, "Menghapus catatan konseling BK").await;
    detail_redirect(&sid, "Catatan konseling BK dihapus")
}
