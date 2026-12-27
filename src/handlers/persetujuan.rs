use super::{
    err_response, flash_of, html_response, load_siswa, non_empty, redirect_to, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{Rombel, Siswa, SISWA_SELECT};
use crate::views::{
    shell_for, ApprovalView, KenaikanRow, KenaikanTemplate, Opt, PersetujuanTemplate,
};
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

fn status_class(status: &str) -> &'static str {
    match status {
        "menunggu" => "badge-amber",
        "disetujui" => "badge-green",
        "ditolak" => "badge-gray",
        _ => "badge-gray",
    }
}

fn jenis_label(jenis: &str) -> String {
    match jenis {
        "kenaikan_kelas" => "Kenaikan Kelas Massal".to_string(),
        "buka_kunci" => "Buka Kunci Arsip".to_string(),
        other => other.to_string(),
    }
}

fn ringkas(jenis: &str, detail: &str) -> String {
    if jenis == "kenaikan_kelas" {
        let n = detail.lines().filter(|l| l.starts_with("SISWA=")).count();
        format!("Kenaikan kelas massal ({} siswa)", n)
    } else {
        detail
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(120)
            .collect::<String>()
    }
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT a.id AS id, a.jenis AS jenis, a.detail AS detail, a.status AS status, \
         a.created_at AS created_at, a.diajukan_oleh AS diajukan_oleh, \
         u.nama AS diajukan_nama \
         FROM approval_requests a LEFT JOIN users u ON u.id = a.diajukan_oleh \
         WHERE a.sekolah_id = $1 ORDER BY a.created_at DESC LIMIT 100",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<ApprovalView> = rows
        .iter()
        .map(|r| {
            let jenis = crate::db::col_s(r, "jenis");
            let status = crate::db::col_s(r, "status");
            let diajukan = crate::db::col_s(r, "diajukan_oleh");
            ApprovalView {
                id: crate::db::col_s(r, "id"),
                jenis_label: jenis_label(&jenis),
                detail_ringkas: ringkas(&jenis, &crate::db::col_s(r, "detail")),
                diajukan_oleh_nama: crate::db::col_so(r, "diajukan_nama")
                    .unwrap_or_else(|| "-".to_string()),
                status: status.clone(),
                status_class: status_class(&status).to_string(),
                created_at: crate::db::col_s(r, "created_at"),
                can_decide: user.is_kepsek()
                    && status == "menunggu"
                    && diajukan != user.user_id,
            }
        })
        .collect();
    html_response(PersetujuanTemplate {
        shell: shell_for(&st.db, &user, "Pusat Persetujuan", flash_of(&params)).await,
        rows: items,
        is_kepsek: user.is_kepsek(),
    })
}

pub async fn ajukan_buka_kunci(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if !(user.is_tu() && s.locked()) {
        return forbidden();
    }
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM approval_requests WHERE sekolah_id = $1 AND jenis = $2 AND entitas_id = $3 AND status = 'menunggu'",
    ))
    .bind(&user.sekolah_id)
    .bind("buka_kunci")
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return redirect_to(&format!("/siswa/{}?msg=Pengajuan+buka+kunci+sudah+menunggu+persetujuan", s.id));
    }
    let detail = format!("Buka kunci buku induk {} ({})", s.nama, s.nomor_induk);
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO approval_requests (id, sekolah_id, diajukan_oleh, jenis, entitas, entitas_id, detail, status, disetujui_oleh, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&user.user_id)
    .bind("buka_kunci")
    .bind("siswa")
    .bind(&s.id)
    .bind(&detail)
    .bind("menunggu")
    .bind(Option::<String>::None)
    .bind(now_str())
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ajukan_buka_kunci", "siswa", &s.id, &detail).await;
    super::notify_role(&st.db, &user.sekolah_id, "kepsek", "Pengajuan buka kunci", &detail).await;
    redirect_to(&format!("/siswa/{}?msg=Pengajuan+buka+kunci+terkirim+ke+Kepala+Sekolah", s.id))
}

async fn decide_inner(
    st: &AppState,
    user: &AuthUser,
    id: &str,
    approve: bool,
) -> Response {
    if !user.is_kepsek() {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM approval_requests WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let req = match rows.into_iter().next() {
        Some(r) => r,
        None => return err_response(StatusCode::NOT_FOUND, "Pengajuan tidak ditemukan."),
    };
    let status = crate::db::col_s(&req, "status");
    let jenis = crate::db::col_s(&req, "jenis");
    let entitas_id = crate::db::col_s(&req, "entitas_id");
    let detail = crate::db::col_s(&req, "detail");
    let diajukan_oleh = crate::db::col_s(&req, "diajukan_oleh");
    if status != "menunggu" {
        return redirect_to("/persetujuan?msg=Pengajuan+ini+sudah+diproses");
    }
    if diajukan_oleh == user.user_id {
        return redirect_to("/persetujuan?msg=Tidak+dapat+menyetujui+pengajuan+sendiri");
    }

    if !approve {
        let _ = sqlx::query(&st.db.q(
            "UPDATE approval_requests SET status = 'ditolak', disetujui_oleh = $1, updated_at = $2 WHERE id = $3",
        ))
        .bind(&user.user_id)
        .bind(now_str())
        .bind(id)
        .execute(&st.db.pool)
        .await;
        audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tolak_persetujuan", "approval", id, &jenis).await;
        super::notify(&st.db, &user.sekolah_id, &diajukan_oleh, "Pengajuan ditolak", &format!("Pengajuan {} ditolak Kepala Sekolah.", jenis_label(&jenis))).await;
        return redirect_to("/persetujuan?msg=Pengajuan+ditolak");
    }

    // Eksekusi berdasarkan jenis pengajuan.
    let summary: String = match jenis.as_str() {
        "buka_kunci" => match load_siswa(&st.db, &user.sekolah_id, &entitas_id).await {
            Some(s) => {
                let _ = sqlx::query(&st.db.q(
                    "UPDATE siswa SET status = 'Aktif', updated_at = $1 WHERE id = $2 AND sekolah_id = $3",
                ))
                .bind(now_str())
                .bind(&s.id)
                .bind(&user.sekolah_id)
                .execute(&st.db.pool)
                .await;
                format!("Kunci dibuka: {}", s.nama)
            }
            None => "Siswa tidak ditemukan".to_string(),
        },
        "kenaikan_kelas" => match execute_kenaikan(st, user, &detail).await {
            Ok(sum) => sum,
            Err(e) => {
                return redirect_to(&format!(
                    "/persetujuan?msg=Gagal+eksekusi:+{}",
                    e.replace(' ', "+")
                ))
            }
        },
        _ => "Jenis pengajuan tidak dikenali".to_string(),
    };

    let _ = sqlx::query(&st.db.q(
        "UPDATE approval_requests SET status = 'disetujui', disetujui_oleh = $1, updated_at = $2 WHERE id = $3",
    ))
    .bind(&user.user_id)
    .bind(now_str())
    .bind(id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "setujui_persetujuan", "approval", id, &summary).await;
    super::notify(&st.db, &user.sekolah_id, &diajukan_oleh, "Pengajuan disetujui", &summary).await;
    redirect_to(&format!(
        "/persetujuan?msg={}",
        summary.replace(' ', "+").replace(',', "%2C")
    ))
}

pub async fn setujui(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    decide_inner(&st, &user, &id, true).await
}

pub async fn tolak(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    decide_inner(&st, &user, &id, false).await
}

// ---------- Wizard tahun ajaran baru & kenaikan kelas ----------

async fn tahun_aktif(st: &AppState, sekolah_id: &str) -> Option<(String, String)> {
    let rows = sqlx::query(&st.db.q(
        "SELECT id, nama FROM tahun_ajaran WHERE sekolah_id = $1 AND aktif = 1 LIMIT 1",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .map(|r| (crate::db::col_s(&r, "id"), crate::db::col_s(&r, "nama")))
}

fn naikkan_nama_rombel(nama: &str) -> Option<String> {
    let t = nama.trim();
    if let Some(rest) = t.strip_prefix("XII ") {
        None
    } else if let Some(rest) = t.strip_prefix("XI ") {
        Some(format!("XII {}", rest))
    } else if let Some(rest) = t.strip_prefix("X ") {
        Some(format!("XI {}", rest))
    } else {
        // Tanpa awalan romawi: tambahkan penanda (tetap dapat dikelola manual).
        Some(format!("{} (naik tingkat)", t))
    }
}

fn trailing_token(nama: &str) -> String {
    nama.split_whitespace().last().unwrap_or("").to_string()
}

pub async fn kenaikan_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let aktif = tahun_aktif(&st, &user.sekolah_id).await;
    let (ta_aktif_id, ta_aktif_nama) = aktif.clone().unwrap_or_default();

    let tarows = sqlx::query(&st.db.q(
        "SELECT * FROM tahun_ajaran WHERE sekolah_id = $1 ORDER BY nama DESC",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut ta_options: Vec<Opt> = Vec::new();
    let mut default_target = String::new();
    for r in &tarows {
        let id = crate::db::col_s(r, "id");
        let nama = crate::db::col_s(r, "nama");
        let is_aktif = col_i(r, "aktif") != 0;
        if !is_aktif && default_target.is_empty() {
            default_target = id.clone();
        }
        ta_options.push(Opt {
            id: id.clone(),
            label: if is_aktif {
                format!("{} (aktif)", nama)
            } else {
                nama
            },
        });
        let _ = id;
    }
    let ta_target_id = params
        .get("ta")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_target);

    let mut rows_view: Vec<KenaikanRow> = Vec::new();
    let bisa_ajukan = !ta_target_id.is_empty() && ta_target_id != ta_aktif_id;
    if bisa_ajukan {
        let binds: Vec<BV> = vec![
            BV::S(user.sekolah_id.clone()),
            BV::S(ta_aktif_id.clone()),
        ];
        let sql = format!(
            "{} WHERE s.sekolah_id = $1 AND r.tahun_ajaran_id = $2 AND s.status = 'Aktif' \
             ORDER BY j.nama, s.tingkat, s.nama",
            SISWA_SELECT
        );
        let srows = sqlx::query(&st.db.q(&sql))
            .with_args(&binds)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
        rows_view = srows
            .iter()
            .map(|r| {
                let s = Siswa::from_row(r);
                KenaikanRow {
                    siswa_id: s.id.clone(),
                    nama: s.nama.clone(),
                    rombel_nama: s.rombel_nama.clone(),
                    tingkat_label: s.tingkat_label(),
                    sel_naik: s.tingkat < 12,
                    sel_tinggal: false,
                    sel_lulus: s.tingkat >= 12,
                }
            })
            .collect();
    }

    html_response(KenaikanTemplate {
        shell: shell_for(&st.db, &user, "Tahun Ajaran Baru & Kenaikan Kelas", flash_of(&params)).await,
        ta_options,
        ta_target_id: ta_target_id.clone(),
        ta_aktif_nama,
        rows: rows_view,
        bisa_ajukan,
        pesan: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TaBaruForm {
    pub nama: String,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
}

pub async fn kenaikan_create_ta(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<TaBaruForm>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return redirect_to("/tahun-ajaran-baru?msg=Nama+tahun+ajaran+wajib+diisi");
    }
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM tahun_ajaran WHERE sekolah_id = $1 AND nama = $2",
    ))
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return redirect_to("/tahun-ajaran-baru?msg=Tahun+ajaran+sudah+ada");
    }
    let (ta_aktif_id, _) = match tahun_aktif(&st, &user.sekolah_id).await {
        Some(v) => v,
        None => return redirect_to("/tahun-ajaran-baru?msg=Belum+ada+tahun+ajaran+aktif"),
    };
    let ta_baru_id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO tahun_ajaran (id, sekolah_id, nama, aktif, tanggal_mulai, tanggal_selesai) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(&ta_baru_id)
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .bind(0)
    .bind(non_empty(&f.tanggal_mulai))
    .bind(non_empty(&f.tanggal_selesai))
    .execute(&st.db.pool)
    .await;

    // Salin struktur rombel tingkat < XII menjadi rombel tingkat berikutnya.
    let rrows = sqlx::query(&st.db.q(
        "SELECT * FROM rombel WHERE tahun_ajaran_id = $1 AND sekolah_id = $2 ORDER BY tingkat, nama",
    ))
    .bind(&ta_aktif_id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut tersalin = 0i64;
    for r in &rrows {
        let rb = Rombel::from_row(r);
        if rb.tingkat >= 12 {
            continue;
        }
        let nama_baru = match naikkan_nama_rombel(&rb.nama) {
            Some(n) => n,
            None => continue,
        };
        let exists = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM rombel WHERE tahun_ajaran_id = $1 AND nama = $2",
        ))
        .bind(&ta_baru_id)
        .bind(&nama_baru)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if exists.into_iter().next().map(|x| col_i(&x, "c")).unwrap_or(0) > 0 {
            continue;
        }
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO rombel (id, sekolah_id, tahun_ajaran_id, jurusan_id, nama, tingkat, wali_nama, wali_user_id, ruang) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        ))
        .bind(new_id())
        .bind(&user.sekolah_id)
        .bind(&ta_baru_id)
        .bind(&rb.jurusan_id)
        .bind(&nama_baru)
        .bind(rb.tingkat + 1)
        .bind(non_empty(&rb.wali_nama))
        .bind(non_empty(&rb.wali_user_id))
        .bind(non_empty(&rb.ruang))
        .execute(&st.db.pool)
        .await;
        tersalin += 1;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_tahun_ajaran_baru", "tahun_ajaran", &ta_baru_id, &format!("{} - {} rombel disalin untuk kenaikan", f.nama.trim(), tersalin)).await;
    redirect_to(&format!(
        "/tahun-ajaran-baru?ta={}&msg=Tahun+ajaran+baru+dibuat.+{}+rombel+disalin.+Periksa+pratinjau+lalu+ajukan+persetujuan.",
        ta_baru_id, tersalin
    ))
}

pub async fn kenaikan_ajukan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(fields): Form<HashMap<String, String>>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let ta_baru_id = fields.get("ta_target_id").cloned().unwrap_or_default();
    let (ta_aktif_id, _) = match tahun_aktif(&st, &user.sekolah_id).await {
        Some(v) => v,
        None => return redirect_to("/tahun-ajaran-baru?msg=Belum+ada+tahun+ajaran+aktif"),
    };
    if ta_baru_id.is_empty() || ta_baru_id == ta_aktif_id {
        return redirect_to("/tahun-ajaran-baru?msg=Pilih+tahun+ajaran+tujuan+yang+valid");
    }
    let binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(ta_aktif_id.clone()),
    ];
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND r.tahun_ajaran_id = $2 AND s.status = 'Aktif' ORDER BY s.nama",
        SISWA_SELECT
    );
    let srows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    if srows.is_empty() {
        return redirect_to("/tahun-ajaran-baru?msg=Tidak+ada+siswa+aktif+pada+tahun+ajaran+aktif");
    }
    let mut detail = format!("TA_BARU={}\nDARI_TA={}\n", ta_baru_id, ta_aktif_id);
    for r in &srows {
        let s = Siswa::from_row(r);
        let key = format!("status_{}", s.id);
        let chosen = fields
            .get(&key)
            .cloned()
            .unwrap_or_else(|| {
                if s.tingkat >= 12 { "Lulus".to_string() } else { "Naik".to_string() }
            });
        let stt = match chosen.as_str() {
            "Tinggal" | "Lulus" => chosen.as_str(),
            _ => "Naik",
        };
        detail.push_str(&format!("SISWA={}|{}\n", s.id, stt));
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO approval_requests (id, sekolah_id, diajukan_oleh, jenis, entitas, entitas_id, detail, status, disetujui_oleh, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&user.user_id)
    .bind("kenaikan_kelas")
    .bind("tahun_ajaran")
    .bind(&ta_baru_id)
    .bind(&detail)
    .bind("menunggu")
    .bind(Option::<String>::None)
    .bind(now_str())
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ajukan_kenaikan", "tahun_ajaran", &ta_baru_id, "Pengajuan kenaikan kelas massal").await;
    super::notify_role(&st.db, &user.sekolah_id, "kepsek", "Pengajuan kenaikan kelas", "TU mengajukan kenaikan kelas massal. Silakan periksa dan setujui di Pusat Persetujuan.").await;
    redirect_to("/persetujuan?msg=Pengajuan+kenaikan+kelas+terkirim+ke+Kepala+Sekolah")
}

async fn execute_kenaikan(
    st: &AppState,
    user: &AuthUser,
    detail: &str,
) -> Result<String, String> {
    let mut ta_baru: Option<String> = None;
    let mut ta_dari: Option<String> = None;
    let mut decisions: Vec<(String, String)> = Vec::new();
    for line in detail.lines() {
        if let Some(v) = line.strip_prefix("TA_BARU=") {
            ta_baru = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("DARI_TA=") {
            ta_dari = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("SISWA=") {
            let mut parts = v.split('|');
            let sid = parts.next().unwrap_or("").trim().to_string();
            let stt = parts.next().unwrap_or("Naik").trim().to_string();
            if !sid.is_empty() {
                decisions.push((sid, stt));
            }
        }
    }
    let ta_baru_id = ta_baru.ok_or("Data tahun ajaran tujuan tidak lengkap")?;
    let _ = ta_dari; // asal divalidasi lewat rombel siswa saat eksekusi
    if decisions.is_empty() {
        return Err("Tidak ada keputusan siswa".to_string());
    }

    // Aktifkan tahun ajaran baru.
    let _ = sqlx::query(&st.db.q(
        "UPDATE tahun_ajaran SET aktif = 0 WHERE sekolah_id = $1",
    ))
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE tahun_ajaran SET aktif = 1 WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&ta_baru_id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;

    let today = crate::db::today_str();
    let (mut naik, mut tinggal, mut lulus, mut dilewati) = (0i64, 0i64, 0i64, 0i64);

    for (sid, keputusan) in &decisions {
        let s = match load_siswa(&st.db, &user.sekolah_id, sid).await {
            Some(v) => v,
            None => {
                dilewati += 1;
                continue;
            }
        };
        if s.status != "Aktif" {
            dilewati += 1;
            continue;
        }
        let final_status = match keputusan.as_str() {
            "Tinggal" => "Tinggal",
            "Lulus" => "Lulus",
            _ => "Naik",
        };
        let _ = sqlx::query(&st.db.q(
            "UPDATE siswa_kelas_history SET status = $1, berlaku_sampai = $2 WHERE siswa_id = $3 AND berlaku_sampai IS NULL",
        ))
        .bind(final_status)
        .bind(&today)
        .bind(&s.id)
        .execute(&st.db.pool)
        .await;

        if final_status == "Lulus" {
            let _ = sqlx::query(&st.db.q(
                "UPDATE siswa SET status = 'Lulus', updated_at = $1 WHERE id = $2 AND sekolah_id = $3",
            ))
            .bind(now_str())
            .bind(&s.id)
            .bind(&user.sekolah_id)
            .execute(&st.db.pool)
            .await;
            lulus += 1;
            continue;
        }

        let target_tingkat = if final_status == "Naik" {
            s.tingkat + 1
        } else {
            s.tingkat
        };
        // Cari rombel tujuan pada tahun ajaran baru (jurusan sama, tingkat target).
        let trows = sqlx::query(&st.db.q(
            "SELECT * FROM rombel WHERE tahun_ajaran_id = $1 AND jurusan_id = $2 AND tingkat = $3 ORDER BY nama",
        ))
        .bind(&ta_baru_id)
        .bind(&s.jurusan_id)
        .bind(target_tingkat)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let targets: Vec<Rombel> = trows.iter().map(Rombel::from_row).collect();
        let suffix = trailing_token(&s.rombel_nama);
        let chosen = targets
            .iter()
            .find(|t| trailing_token(&t.nama) == suffix && !suffix.is_empty())
            .or_else(|| targets.first());
        let (rombel_id, jurusan_id, wali_nama, ta_for_history) = match chosen {
            Some(t) => (
                t.id.clone(),
                t.jurusan_id.clone(),
                t.wali_nama.clone(),
                ta_baru_id.clone(),
            ),
            None => (
                s.rombel_id.clone(),
                s.jurusan_id.clone(),
                String::new(),
                ta_baru_id.clone(),
            ),
        };
        let binds: Vec<BV> = vec![
            BV::O(Some(rombel_id.clone())),
            BV::O(Some(jurusan_id.clone())),
            BV::I(target_tingkat),
            BV::S(now_str()),
            BV::S(s.id.clone()),
            BV::S(user.sekolah_id.clone()),
        ];
        let _ = sqlx::query(&st.db.q(
            "UPDATE siswa SET rombel_id = $1, jurusan_id = $2, tingkat = $3, updated_at = $4 WHERE id = $5 AND sekolah_id = $6",
        ))
        .with_args(&binds)
        .execute(&st.db.pool)
        .await;
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        ))
        .bind(new_id())
        .bind(&s.id)
        .bind(&user.sekolah_id)
        .bind(&ta_for_history)
        .bind(&rombel_id)
        .bind(&jurusan_id)
        .bind(target_tingkat)
        .bind(&wali_nama)
        .bind("Aktif")
        .bind(if final_status == "Naik" {
            "Naik kelas (massal)"
        } else {
            "Tinggal kelas (massal)"
        })
        .bind(&today)
        .bind(Option::<String>::None)
        .bind(now_str())
        .execute(&st.db.pool)
        .await;
        if final_status == "Naik" {
            naik += 1;
        } else {
            tinggal += 1;
        }
    }

    Ok(format!(
        "Kenaikan kelas selesai: naik {}, tinggal {}, lulus {}, dilewati {}",
        naik, tinggal, lulus, dilewati
    ))
}
