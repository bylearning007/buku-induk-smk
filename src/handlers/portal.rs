use super::{
    can_view_siswa, err_response, flash_of, html_response, load_siswa, non_empty, redirect_to,
    semester_of_date, ta_aktif, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{Jadwal, Pkl, Siswa, TAGIHAN_SELECT};
use crate::views::{
    shell_for, AnakCard, BkkTemplate, IndustriPortalTemplate, LamaranView, LowonganView,
    MengajarItem, OrtuDashboardTemplate, OrtuDetailTemplate, PlacementView, PortalSiswaTemplate,
    TracerAdminRow, TracerAdminTemplate, TracerView,
};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn is_siswa_role(user: &AuthUser) -> bool {
    user.role == "siswa"
}

async fn linked_siswa(st: &AppState, user: &AuthUser) -> Option<Siswa> {
    let sid = user.siswa_id.clone()?;
    load_siswa(&st.db, &user.sekolah_id, &sid).await
}

pub async fn ortu_children_ids(st: &AppState, user: &AuthUser) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    if let Some(primary) = &user.siswa_id {
        ids.push(primary.clone());
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT siswa_id FROM relasi_orang_tua WHERE user_id = $1 ORDER BY created_at",
    ))
    .bind(&user.user_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    for r in &rows {
        let id = crate::db::col_s(r, "siswa_id");
        if !id.is_empty() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

async fn can_view_child(st: &AppState, user: &AuthUser, siswa_id: &str) -> bool {
    if user.role == "siswa" {
        return user.siswa_id.as_deref() == Some(siswa_id);
    }
    if user.role == "orang_tua" {
        return ortu_children_ids(st, user).await.iter().any(|id| id == siswa_id);
    }
    false
}

fn hari_ini() -> i64 {
    use chrono::Datelike;
    crate::db::now_local().weekday().num_days_from_monday() as i64 + 1
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn csv_response(body: String, filename: &str) -> Response {
    let mut resp = Response::new(Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    if let Ok(v) = header::HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        filename
    )) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, v);
    }
    resp.into_response()
}

// ---------- Portal Siswa & Alumni ----------

async fn lowongan_aktif(st: &AppState, sekolah_id: &str) -> Vec<LowonganView> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM lowongan_bkk WHERE sekolah_id = $1 AND aktif = 1 ORDER BY batas_akhir, created_at DESC",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let today = crate::db::today_str();
    rows.iter()
        .filter_map(|r| {
            let batas = crate::db::col_s(r, "batas_akhir");
            if batas.is_empty() || batas >= today {
                Some(LowonganView {
                    id: crate::db::col_s(r, "id"),
                    judul: crate::db::col_s(r, "judul"),
                    perusahaan: crate::db::col_s(r, "perusahaan"),
                    deskripsi: crate::db::col_s(r, "deskripsi"),
                    kontak: crate::db::col_s(r, "kontak"),
                    batas_akhir: batas,
                })
            } else {
                None
            }
        })
        .collect()
}

pub async fn portal_saya(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !is_siswa_role(&user) {
        return forbidden();
    }
    let s = match linked_siswa(&st, &user).await {
        Some(v) => v,
        None => {
            return err_response(
                StatusCode::FORBIDDEN,
                "Akun siswa Anda belum tertaut ke data buku induk. Hubungi Tata Usaha.",
            )
        }
    };
    let is_alumni = s.status == "Lulus";
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&crate::db::today_str()).to_string();
    let (hadir, izin, sakit, alpa) =
        crate::handlers::rapor::absensi_counts(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester)
            .await;

    let nilai_raw =
        crate::handlers::rapor::nilai_rows_of(&st.db, &user.sekolah_id, &s.id, Some(&ta_id), Some(&semester)).await;
    let nilai_rows = crate::handlers::rapor::nilai_views(&st, &user, &s, nilai_raw).await;

    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, m.nama AS mapel_nama, r.nama AS rombel_nama, g.nama AS guru_nama \
         FROM jadwal_pelajaran j \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru g ON g.id = j.guru_id \
         WHERE j.rombel_id = $1 AND j.tahun_ajaran_id = $2 AND j.semester = $3 AND j.hari = $4 \
         ORDER BY j.jp_mulai",
    ))
    .bind(&s.rombel_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(hari_ini())
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jadwal_hari_ini: Vec<MengajarItem> = jrows
        .iter()
        .map(|r| {
            let j = Jadwal::from_row(r);
            MengajarItem {
                jadwal_id: j.id.clone(),
                hari_label: crate::models::hari_nama(j.hari),
                jp_label: format!("JP {}-{}", j.jp_mulai, j.jp_selesai),
                mapel_nama: j.mapel_nama.clone(),
                rombel_nama: j.rombel_nama.clone(),
                ruang: j.ruang.clone(),
            }
        })
        .collect();

    let trows = sqlx::query(&st.db.q(&format!(
        "{} WHERE t.siswa_id = $1 ORDER BY t.created_at DESC LIMIT 50",
        TAGIHAN_SELECT
    )))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tagihan_rows: Vec<crate::views::TagihanView> = trows
        .iter()
        .map(|r| crate::handlers::keuangan::tagihan_view(&crate::models::Tagihan::from_row(r)))
        .collect();

    let pkl_rows: Vec<Pkl> = super::pkl_of(&st.db, &s.id).await;

    let trrows = sqlx::query(&st.db.q(
        "SELECT * FROM tracer_study WHERE siswa_id = $1 ORDER BY created_at DESC LIMIT 10",
    ))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tracer_riwayat: Vec<TracerView> = trrows
        .iter()
        .map(|r| TracerView {
            status_terakhir: crate::db::col_s(r, "status_terakhir"),
            institusi: crate::db::col_s(r, "institusi"),
            penghasilan: crate::db::col_s(r, "penghasilan"),
            tanggal: crate::db::col_s(r, "tanggal"),
        })
        .collect();

    html_response(PortalSiswaTemplate {
        shell: shell_for(&st.db, &user, "Portal Saya", flash_of(&params)).await,
        siswa: super::detail_view(&s, &user),
        is_alumni,
        hadir,
        izin,
        sakit,
        alpa,
        nilai_rows,
        jadwal_hari_ini,
        tagihan_rows,
        pkl_rows,
        lowongan: lowongan_aktif(&st, &user.sekolah_id).await,
        tracer_riwayat,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JurnalSendiriForm {
    pub pkl_id: String,
    pub tanggal: String,
    pub kegiatan: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
}

pub async fn portal_jurnal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<JurnalSendiriForm>,
) -> Response {
    if !is_siswa_role(&user) {
        return forbidden();
    }
    let s = match linked_siswa(&st, &user).await {
        Some(v) => v,
        None => return forbidden(),
    };
    if f.kegiatan.trim().is_empty() || f.pkl_id.trim().is_empty() {
        return redirect_to("/portal-saya?msg=Isi+kegiatan+dan+pilih+data+PKL");
    }
    let prows = sqlx::query(&st.db.q(
        "SELECT id FROM pkl WHERE id = $1 AND siswa_id = $2",
    ))
    .bind(f.pkl_id.trim())
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if prows.is_empty() {
        return redirect_to("/portal-saya?msg=Data+PKL+tidak+valid+untuk+akun+Anda");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO jurnal_pkl (id, sekolah_id, pkl_id, siswa_id, tanggal, kegiatan, jam_mulai, jam_selesai, disetujui, dibuat_oleh, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(f.pkl_id.trim())
    .bind(&s.id)
    .bind(non_empty(&f.tanggal).unwrap_or_else(crate::db::today_str))
    .bind(f.kegiatan.trim())
    .bind(non_empty(&f.jam_mulai))
    .bind(non_empty(&f.jam_selesai))
    .bind(0)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "jurnal_sendiri", "siswa", &s.id, "Jurnal PKL oleh siswa").await;
    redirect_to("/portal-saya?msg=Jurnal+PKL+terkirim.+Menunggu+persetujuan+guru/industri.")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TracerForm {
    pub tanggal: String,
    pub status_terakhir: String,
    pub institusi: String,
    pub penghasilan: String,
}

pub async fn portal_tracer(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<TracerForm>,
) -> Response {
    if !is_siswa_role(&user) {
        return forbidden();
    }
    let s = match linked_siswa(&st, &user).await {
        Some(v) => v,
        None => return forbidden(),
    };
    if s.status != "Lulus" {
        return redirect_to("/portal-saya?msg=Tracer+study+khusus+alumni+(status+lulus)");
    }
    if f.status_terakhir.trim().is_empty() {
        return redirect_to("/portal-saya?msg=Pilih+status+terakhir+Anda");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO tracer_study (id, sekolah_id, siswa_id, user_id, tanggal, status_terakhir, institusi, penghasilan, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&s.id)
    .bind(&user.user_id)
    .bind(non_empty(&f.tanggal).unwrap_or_else(crate::db::today_str))
    .bind(f.status_terakhir.trim())
    .bind(non_empty(&f.institusi))
    .bind(non_empty(&f.penghasilan))
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tracer_isi", "siswa", &s.id, f.status_terakhir.trim()).await;
    redirect_to("/portal-saya?msg=Terima+kasih.+Tracer+study+tersimpan.")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LamarForm {
    pub catatan: String,
}

pub async fn portal_lamar(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(lowongan_id): Path<String>,
    Form(f): Form<LamarForm>,
) -> Response {
    if !is_siswa_role(&user) {
        return forbidden();
    }
    let s = match linked_siswa(&st, &user).await {
        Some(v) => v,
        None => return forbidden(),
    };
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM lamaran_bkk WHERE lowongan_id = $1 AND siswa_id = $2",
    ))
    .bind(&lowongan_id)
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return redirect_to("/portal-saya?msg=Anda+sudah+melamar+lowongan+ini");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO lamaran_bkk (id, sekolah_id, lowongan_id, siswa_id, catatan, tanggal, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&lowongan_id)
    .bind(&s.id)
    .bind(non_empty(&f.catatan))
    .bind(crate::db::today_str())
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "lamar_bkk", "siswa", &s.id, &lowongan_id).await;
    redirect_to("/portal-saya?msg=Lamaran+terkirim.+Semoga+berhasil!")
}

// ---------- Portal Orang Tua ----------

pub async fn ortu_dashboard(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if user.role != "orang_tua" {
        return forbidden();
    }
    let ids = ortu_children_ids(&st, &user).await;
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&crate::db::today_str()).to_string();
    let mut anak: Vec<AnakCard> = Vec::new();
    for sid in &ids {
        let s = match load_siswa(&st.db, &user.sekolah_id, sid).await {
            Some(v) => v,
            None => continue,
        };
        let (rata, cnt) =
            crate::handlers::rapor::rata_rata_siswa(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
        let (h, i, sk, a) =
            crate::handlers::rapor::absensi_counts(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
        let trows = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM tagihan WHERE siswa_id = $1 AND status != 'Lunas'",
        ))
        .bind(&s.id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let ada = trows.into_iter().next().map(|r| col_i(&r, "c") > 0).unwrap_or(false);
        anak.push(AnakCard {
            siswa_id: s.id.clone(),
            nama: s.nama.clone(),
            nomor_induk: s.nomor_induk.clone(),
            rombel_nama: s.rombel_nama.clone(),
            tingkat_label: s.tingkat_label(),
            status: s.status.clone(),
            rata_label: if cnt > 0 {
                crate::models::nilai_label(rata)
            } else {
                "-".to_string()
            },
            hadir: h,
            izin: i,
            sakit: sk,
            alpa: a,
            ada_tunggakan: ada,
        });
    }
    html_response(OrtuDashboardTemplate {
        shell: shell_for(&st.db, &user, "Portal Orang Tua", flash_of(&params)).await,
        anak,
    })
}

pub async fn ortu_detail(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(siswa_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if user.role != "orang_tua" || !can_view_child(&st, &user, &siswa_id).await {
        return forbidden();
    }
    let s = match load_siswa(&st.db, &user.sekolah_id, &siswa_id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&crate::db::today_str()).to_string();
    let nilai_raw =
        crate::handlers::rapor::nilai_rows_of(&st.db, &user.sekolah_id, &s.id, Some(&ta_id), Some(&semester)).await;
    let nilai_rows = crate::handlers::rapor::nilai_views(&st, &user, &s, nilai_raw).await;
    let (hadir, izin, sakit, alpa) =
        crate::handlers::rapor::absensi_counts(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
    let trows = sqlx::query(&st.db.q(&format!(
        "{} WHERE t.siswa_id = $1 ORDER BY t.created_at DESC LIMIT 50",
        TAGIHAN_SELECT
    )))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tagihan_rows: Vec<crate::views::TagihanView> = trows
        .iter()
        .map(|r| crate::handlers::keuangan::tagihan_view(&crate::models::Tagihan::from_row(r)))
        .collect();
    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, m.nama AS mapel_nama, r.nama AS rombel_nama, g.nama AS guru_nama \
         FROM jadwal_pelajaran j \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru g ON g.id = j.guru_id \
         WHERE j.rombel_id = $1 AND j.tahun_ajaran_id = $2 AND j.semester = $3 \
         ORDER BY j.hari, j.jp_mulai",
    ))
    .bind(&s.rombel_id)
    .bind(&ta_id)
    .bind(&semester)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jadwal_rows: Vec<crate::views::JadwalItemView> = jrows
        .iter()
        .map(|r| {
            let j = Jadwal::from_row(r);
            crate::views::JadwalItemView {
                hari_label: crate::models::hari_nama(j.hari),
                jp_label: format!("JP {}-{}", j.jp_mulai, j.jp_selesai),
                mapel_nama: j.mapel_nama.clone(),
                rombel_nama: j.rombel_nama.clone(),
                guru_nama: j.guru_nama.clone(),
                ruang: j.ruang.clone(),
            }
        })
        .collect();
    html_response(OrtuDetailTemplate {
        shell: shell_for(&st.db, &user, "Perkembangan Anak", flash_of(&params)).await,
        siswa: super::detail_view(&s, &user),
        nilai_rows,
        hadir,
        izin,
        sakit,
        alpa,
        tagihan_rows,
        jadwal_rows,
    })
}

// ---------- Portal Industri ----------

async fn industri_of_user(st: &AppState, user: &AuthUser) -> Option<crate::models::Industri> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM industri_pkl WHERE user_id = $1 AND sekolah_id = $2 LIMIT 1",
    ))
    .bind(&user.user_id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| crate::models::Industri::from_row(&r))
}

pub async fn industri_portal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if user.role != "industri" {
        return forbidden();
    }
    let ind = match industri_of_user(&st, &user).await {
        Some(v) => v,
        None => {
            return err_response(
                StatusCode::FORBIDDEN,
                "Akun industri Anda belum tertaut ke data mitra industri. Hubungi TU/Wakasek.",
            )
        }
    };
    let warning = {
        let today = crate::db::today_str();
        !ind.mou_selesai.is_empty()
            && ind.mou_selesai.as_str() <= {
                // <= today+90 hari secara leksikografis cukup untuk peringatan kasar;
                // hitung presisi dengan chrono bila ter-parse.
                match chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d") {
                    Ok(t) => (t + chrono::Duration::days(90)).format("%Y-%m-%d").to_string(),
                    Err(_) => today.clone(),
                }
                .as_str()
            }
    };
    let prows = sqlx::query(&st.db.q(
        "SELECT p.*, s.nama AS siswa_nama, r.nama AS rombel_nama, s.tingkat AS tingkat_siswa \
         FROM pkl p JOIN siswa s ON s.id = p.siswa_id \
         LEFT JOIN rombel r ON r.id = s.rombel_id \
         WHERE p.industri_id = $1 ORDER BY p.created_at DESC",
    ))
    .bind(&ind.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let placements: Vec<PlacementView> = prows
        .iter()
        .map(|r| PlacementView {
            pkl_id: crate::db::col_s(r, "id"),
            siswa_id: crate::db::col_s(r, "siswa_id"),
            siswa_nama: crate::db::col_so(r, "siswa_nama").unwrap_or_default(),
            kelas_label: format!(
                "{} {}",
                crate::models::tingkat_nama(col_i(r, "tingkat_siswa")),
                crate::db::col_so(r, "rombel_nama").unwrap_or_default()
            ),
            periode: format!(
                "{} s.d. {}",
                crate::db::col_s(r, "mulai"),
                crate::db::col_s(r, "selesai")
            ),
            nilai: crate::db::col_s(r, "nilai"),
        })
        .collect();

    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, p.industri AS industri_nama FROM jurnal_pkl j \
         JOIN pkl p ON p.id = j.pkl_id \
         WHERE p.industri_id = $1 AND j.disetujui = 0 \
         ORDER BY j.tanggal DESC LIMIT 50",
    ))
    .bind(&ind.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jurnal_pending: Vec<crate::models::JurnalPkl> =
        jrows.iter().map(crate::models::JurnalPkl::from_row).collect();

    html_response(IndustriPortalTemplate {
        shell: shell_for(&st.db, &user, "Portal Industri", flash_of(&params)).await,
        industri_nama: ind.nama.clone(),
        mou_selesai: ind.mou_selesai.clone(),
        mou_warning: warning,
        placements,
        jurnal_pending,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NilaiPklForm {
    pub pkl_id: String,
    pub nilai: String,
}

pub async fn industri_nilai(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<NilaiPklForm>,
) -> Response {
    if user.role != "industri" {
        return forbidden();
    }
    let ind = match industri_of_user(&st, &user).await {
        Some(v) => v,
        None => return forbidden(),
    };
    if f.pkl_id.trim().is_empty() || f.nilai.trim().is_empty() {
        return redirect_to("/industri-saya?msg=Lengkapi+nilai+PKL");
    }
    let prows = sqlx::query(&st.db.q(
        "SELECT id FROM pkl WHERE id = $1 AND industri_id = $2",
    ))
    .bind(f.pkl_id.trim())
    .bind(&ind.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if prows.is_empty() {
        return redirect_to("/industri-saya?msg=Data+PKL+tidak+valid+untuk+industri+Anda");
    }
    let _ = sqlx::query(&st.db.q("UPDATE pkl SET nilai = $1 WHERE id = $2"))
        .bind(f.nilai.trim())
        .bind(f.pkl_id.trim())
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "nilai_pkl_industri", "pkl", f.pkl_id.trim(), f.nilai.trim()).await;
    redirect_to("/industri-saya?msg=Nilai+PKL+tersimpan")
}

// ---------- BKK & Tracer (admin) ----------

fn can_bkk_manage(user: &AuthUser) -> bool {
    user.is_tu() || user.is_wakasis()
}

pub async fn bkk_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(can_bkk_manage(&user) || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM lowongan_bkk WHERE sekolah_id = $1 ORDER BY created_at DESC",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let lowongan: Vec<LowonganView> = rows
        .iter()
        .map(|r| LowonganView {
            id: crate::db::col_s(r, "id"),
            judul: crate::db::col_s(r, "judul"),
            perusahaan: crate::db::col_s(r, "perusahaan"),
            deskripsi: crate::db::col_s(r, "deskripsi"),
            kontak: crate::db::col_s(r, "kontak"),
            batas_akhir: crate::db::col_s(r, "batas_akhir"),
        })
        .collect();
    let lrows = sqlx::query(&st.db.q(
        "SELECT l.judul AS lowongan_judul, s.nama AS siswa_nama, s.nomor_induk AS nomor_induk, \
         lm.catatan AS catatan, lm.tanggal AS tanggal \
         FROM lamaran_bkk lm \
         JOIN lowongan_bkk l ON l.id = lm.lowongan_id \
         JOIN siswa s ON s.id = lm.siswa_id \
         WHERE lm.sekolah_id = $1 ORDER BY lm.created_at DESC LIMIT 100",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let pelamar: Vec<LamaranView> = lrows
        .iter()
        .map(|r| LamaranView {
            lowongan_judul: crate::db::col_s(r, "lowongan_judul"),
            siswa_nama: crate::db::col_s(r, "siswa_nama"),
            nomor_induk: crate::db::col_s(r, "nomor_induk"),
            catatan: crate::db::col_s(r, "catatan"),
            tanggal: crate::db::col_s(r, "tanggal"),
        })
        .collect();
    html_response(BkkTemplate {
        shell: shell_for(&st.db, &user, "Bursa Kerja Khusus (BKK)", flash_of(&params)).await,
        lowongan,
        pelamar,
        can_manage: can_bkk_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LowonganForm {
    pub judul: String,
    pub perusahaan: String,
    pub deskripsi: String,
    pub kontak: String,
    pub batas_akhir: String,
}

pub async fn bkk_add_lowongan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<LowonganForm>,
) -> Response {
    if !can_bkk_manage(&user) {
        return forbidden();
    }
    if f.judul.trim().is_empty() {
        return redirect_to("/bkk?msg=Judul+lowongan+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO lowongan_bkk (id, sekolah_id, judul, perusahaan, deskripsi, kontak, batas_akhir, aktif, dibuat_oleh, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(f.judul.trim())
    .bind(non_empty(&f.perusahaan))
    .bind(non_empty(&f.deskripsi))
    .bind(non_empty(&f.kontak))
    .bind(non_empty(&f.batas_akhir))
    .bind(1)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "bkk_lowongan_baru", "lowongan", "", f.judul.trim()).await;
    redirect_to("/bkk?msg=Lowongan+ditambahkan")
}

pub async fn bkk_toggle_lowongan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_bkk_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT aktif FROM lowongan_bkk WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let cur = rows.into_iter().next().map(|r| col_i(&r, "aktif")).unwrap_or(1);
    let _ = sqlx::query(&st.db.q(
        "UPDATE lowongan_bkk SET aktif = $1 WHERE id = $2 AND sekolah_id = $3",
    ))
    .bind(if cur != 0 { 0 } else { 1 })
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    redirect_to("/bkk?msg=Status+lowongan+diperbarui")
}

pub async fn tracer_admin(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_wakasis() || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT t.*, s.nama AS siswa_nama, s.nomor_induk AS nomor_induk \
         FROM tracer_study t JOIN siswa s ON s.id = t.siswa_id \
         WHERE t.sekolah_id = $1 ORDER BY t.created_at DESC LIMIT 200",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<TracerAdminRow> = rows
        .iter()
        .map(|r| TracerAdminRow {
            nama_siswa: crate::db::col_s(r, "siswa_nama"),
            nomor_induk: crate::db::col_s(r, "nomor_induk"),
            status_terakhir: crate::db::col_s(r, "status_terakhir"),
            institusi: crate::db::col_s(r, "institusi"),
            penghasilan: crate::db::col_s(r, "penghasilan"),
            tanggal: crate::db::col_s(r, "tanggal"),
        })
        .collect();
    html_response(TracerAdminTemplate {
        shell: shell_for(&st.db, &user, "Tracer Study Alumni", flash_of(&params)).await,
        rows: items,
    })
}

// ---------- Ekspor integrasi ----------

pub async fn export_dapodik_gtk(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !(user.is_tu() || user.is_operator()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM guru WHERE sekolah_id = $1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut out = String::from(
        "nip,nuptk,nama,jenis_kelamin,agama,status_kepegawaian,jabatan,bidang_keahlian,sertifikat_no,sertifikat_mapel,telepon,email\n",
    );
    for r in &rows {
        let g = crate::models::Guru::from_row(r);
        let fields: Vec<String> = vec![
            g.nip, g.nuptk, g.nama, g.jenis_kelamin, g.agama, g.status_kepegawaian,
            g.jabatan, g.bidang_keahlian, g.sertifikat_no, g.sertifikat_mapel, g.telepon, g.email,
        ];
        out.push_str(
            &fields
                .iter()
                .map(|f| csv_escape(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    csv_response(out, "dapodik-gtk.csv")
}

pub async fn export_dapodik_rombel(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !(user.is_tu() || user.is_operator() || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT ta.nama AS ta_nama, r.nama AS rombel_nama, r.tingkat AS tingkat, j.kode AS jurusan_kode, \
         r.wali_nama AS wali_nama, (SELECT COUNT(*) FROM siswa s WHERE s.rombel_id = r.id AND s.status = 'Aktif') AS peserta \
         FROM rombel r \
         LEFT JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         LEFT JOIN jurusan j ON j.id = r.jurusan_id \
         WHERE r.sekolah_id = $1 ORDER BY ta.nama DESC, r.tingkat, r.nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut out = String::from("tahun_ajaran,rombel,tingkat,jurusan,wali_kelas,jumlah_peserta_aktif\n");
    for r in &rows {
        out.push_str(&format!(
            "{},{},{},{},{},{}\n",
            csv_escape(&crate::db::col_s(r, "ta_nama")),
            csv_escape(&crate::db::col_s(r, "rombel_nama")),
            col_i(r, "tingkat"),
            csv_escape(&crate::db::col_s(r, "jurusan_kode")),
            csv_escape(&crate::db::col_s(r, "wali_nama")),
            col_i(r, "peserta"),
        ));
    }
    csv_response(out, "dapodik-rombel.csv")
}

pub async fn export_pip(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !(user.is_tu() || user.is_kepsek() || user.is_wakasis()) {
        return forbidden();
    }
    // Calon PIP: siswa aktif dengan penghasilan ayah pada dua golongan terendah.
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE s.sekolah_id = $1 AND s.status = 'Aktif' ORDER BY s.nama LIMIT 500",
        crate::models::SISWA_SELECT
    )))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut out = String::from("nisn,nama,rombel,ayah,pekerjaan_ayah,penghasilan_ayah\n");
    for r in &rows {
        let s = Siswa::from_row(r);
        let orows = sqlx::query(&st.db.q(
            "SELECT nama, pekerjaan, penghasilan FROM orang_tua WHERE siswa_id = $1 AND hubungan = 'Ayah' LIMIT 1",
        ))
        .bind(&s.id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if let Some(o) = orows.into_iter().next() {
            let penghasilan = crate::db::col_s(&o, "penghasilan");
            let rendah = penghasilan.contains("< Rp1")
                || penghasilan.contains("Rp1.000.000 - Rp2.000.000");
            if rendah {
                out.push_str(&format!(
                    "{},{},{},{},{},{}\n",
                    csv_escape(&s.nisn),
                    csv_escape(&s.nama),
                    csv_escape(&s.rombel_nama),
                    csv_escape(&crate::db::col_s(&o, "nama")),
                    csv_escape(&crate::db::col_s(&o, "pekerjaan")),
                    csv_escape(&penghasilan),
                ));
            }
        }
    }
    csv_response(out, "calon-pip.csv")
}

pub async fn export_tracer(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !(user.is_tu() || user.is_wakasis() || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT t.*, s.nama AS siswa_nama, s.nomor_induk AS nomor_induk, s.nisn AS nisn \
         FROM tracer_study t JOIN siswa s ON s.id = t.siswa_id \
         WHERE t.sekolah_id = $1 ORDER BY t.created_at DESC",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut out =
        String::from("nisn,nama,nomor_induk,tanggal,status_terakhir,institusi,penghasilan\n");
    for r in &rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            csv_escape(&crate::db::col_s(r, "nisn")),
            csv_escape(&crate::db::col_s(r, "siswa_nama")),
            csv_escape(&crate::db::col_s(r, "nomor_induk")),
            csv_escape(&crate::db::col_s(r, "tanggal")),
            csv_escape(&crate::db::col_s(r, "status_terakhir")),
            csv_escape(&crate::db::col_s(r, "institusi")),
            csv_escape(&crate::db::col_s(r, "penghasilan")),
        ));
    }
    csv_response(out, "tracer-study.csv")
}
