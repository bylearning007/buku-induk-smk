use super::{
    err_response, flash_of, html_response, is_locked_rapor, load_siswa, non_empty, redirect_to,
    semester_of_date, ta_aktif,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{hari_nama, Jadwal, Penugasan, Siswa, SISWA_SELECT};
use crate::views::{
    shell_for, AbsensiRow, AbsensiTemplate, MengajarItem, MengajarTemplate, PenugasanView,
};
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Form;
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

async fn siswa_of_rombel(st: &AppState, sekolah_id: &str, rombel_id: &str) -> Vec<Siswa> {
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND s.rombel_id = $2 AND s.status = 'Aktif' ORDER BY s.nama",
        SISWA_SELECT
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .bind(sekolah_id)
        .bind(rombel_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    rows.iter().map(Siswa::from_row).collect()
}

async fn existing_status(
    st: &AppState,
    tanggal: &str,
    rombel_id: &str,
    sumber: &str,
    jadwal_id: Option<&str>,
) -> HashMap<String, String> {
    let binds: Vec<super::BV> = vec![
        super::BV::S(tanggal.to_string()),
        super::BV::S(rombel_id.to_string()),
        super::BV::S(sumber.to_string()),
    ];
    let _ = binds;
    let (sql, binds2): (String, Vec<super::BV>) = match jadwal_id {
        Some(jid) => (
            "SELECT siswa_id, status FROM absensi WHERE tanggal = $1 AND rombel_id = $2 AND sumber = $3 AND jadwal_id = $4".to_string(),
            vec![
                super::BV::S(tanggal.to_string()),
                super::BV::S(rombel_id.to_string()),
                super::BV::S(sumber.to_string()),
                super::BV::S(jid.to_string()),
            ],
        ),
        None => (
            "SELECT siswa_id, status FROM absensi WHERE tanggal = $1 AND rombel_id = $2 AND sumber = $3 AND jadwal_id IS NULL".to_string(),
            vec![
                super::BV::S(tanggal.to_string()),
                super::BV::S(rombel_id.to_string()),
                super::BV::S(sumber.to_string()),
            ],
        ),
    };
    use super::BindAll;
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds2)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    rows.iter()
        .map(|r| {
            (
                crate::db::col_s(r, "siswa_id"),
                crate::db::col_s(r, "status"),
            )
        })
        .collect()
}

fn rows_view(siswa: &[Siswa], existing: &HashMap<String, String>) -> Vec<AbsensiRow> {
    siswa
        .iter()
        .map(|s| {
            let stt = existing.get(&s.id).cloned().unwrap_or_else(|| "Hadir".to_string());
            AbsensiRow {
                siswa_id: s.id.clone(),
                nama: s.nama.clone(),
                nomor_induk: s.nomor_induk.clone(),
                sel_hadir: stt == "Hadir",
                sel_izin: stt == "Izin",
                sel_sakit: stt == "Sakit",
                sel_alpa: stt == "Alpa",
            }
        })
        .collect()
}

pub async fn harian_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_wakasis() || user.is_wali() || user.is_kepsek()) {
        return forbidden();
    }
    let tanggal = params
        .get("tanggal")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(crate::db::today_str);
    let options = crate::handlers::guru::rombel_options(&st, &user.sekolah_id).await;
    let rombel_id = if user.is_wali() {
        user.rombel_id.clone().unwrap_or_default()
    } else {
        params
            .get("rombel_id")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| options.first().map(|o| o.id.clone()).unwrap_or_default())
    };
    let siswa = siswa_of_rombel(&st, &user.sekolah_id, &rombel_id).await;
    let existing = existing_status(&st, &tanggal, &rombel_id, "Harian", None).await;
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&tanggal);
    let terkunci = is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, semester, &rombel_id).await;
    html_response(AbsensiTemplate {
        shell: shell_for(&st.db, &user, "Absensi Harian", flash_of(&params)).await,
        tanggal: tanggal.clone(),
        rombel_id: rombel_id.clone(),
        rombel_options: options,
        rows: rows_view(&siswa, &existing),
        sumber_label: "Harian".to_string(),
        jadwal_id: None,
        bisa_simpan: !terkunci || user.is_tu() || user.is_kepsek(),
        terkunci,
    })
}

async fn save_core(
    st: &AppState,
    user: &AuthUser,
    tanggal: &str,
    rombel_id: &str,
    sumber: &str,
    jadwal_id: Option<String>,
    guru_id: Option<String>,
    fields: &HashMap<String, String>,
) -> Result<i64, String> {
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id)
        .await
        .ok_or("Tidak ada tahun ajaran aktif")?;
    let semester = semester_of_date(tanggal);
    let terkunci = is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, semester, rombel_id).await;
    if terkunci && !(user.is_tu() || user.is_kepsek()) {
        return Err("Semester rombel ini sudah dikunci. Hubungi TU/Kepala Sekolah.".to_string());
    }
    let siswa = siswa_of_rombel(st, &user.sekolah_id, rombel_id).await;
    let month_start = format!("{}-01", &tanggal[..7.min(tanggal.len())]);
    let mut saved = 0i64;
    for s in &siswa {
        let key = format!("status_{}", s.id);
        let status = fields
            .get(&key)
            .cloned()
            .unwrap_or_else(|| "Hadir".to_string());
        let status = match status.as_str() {
            "Izin" | "Sakit" | "Alpa" => status.as_str(),
            _ => "Hadir",
        };
        let keterangan = fields
            .get(&format!("ket_{}", s.id))
            .cloned()
            .unwrap_or_default();
        // Cari baris yang ada
        let (sql, binds): (String, Vec<super::BV>) = match &jadwal_id {
            Some(jid) => (
                "SELECT id FROM absensi WHERE siswa_id = $1 AND tanggal = $2 AND sumber = $3 AND jadwal_id = $4".to_string(),
                vec![
                    super::BV::S(s.id.clone()),
                    super::BV::S(tanggal.to_string()),
                    super::BV::S(sumber.to_string()),
                    super::BV::S(jid.clone()),
                ],
            ),
            None => (
                "SELECT id FROM absensi WHERE siswa_id = $1 AND tanggal = $2 AND sumber = $3 AND jadwal_id IS NULL".to_string(),
                vec![
                    super::BV::S(s.id.clone()),
                    super::BV::S(tanggal.to_string()),
                    super::BV::S(sumber.to_string()),
                ],
            ),
        };
        use super::BindAll;
        let existing = sqlx::query(&st.db.q(&sql))
            .with_args(&binds)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
        if let Some(r) = existing.into_iter().next() {
            let aid = crate::db::col_s(&r, "id");
            let _ = sqlx::query(&st.db.q(
                "UPDATE absensi SET status = $1, keterangan = $2, dicatat_oleh_user = $3, dicatat_oleh_nama = $4, updated_at = $5 WHERE id = $6",
            ))
            .bind(status)
            .bind(non_empty(&keterangan))
            .bind(&user.user_id)
            .bind(&user.nama)
            .bind(now_str())
            .bind(&aid)
            .execute(&st.db.pool)
            .await;
        } else {
            let _ = sqlx::query(&st.db.q(
                "INSERT INTO absensi (id, sekolah_id, siswa_id, rombel_id, tahun_ajaran_id, semester, tanggal, status, keterangan, sumber, jadwal_id, guru_id, dicatat_oleh_user, dicatat_oleh_nama, created_at, updated_at) \
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
            ))
            .bind(new_id())
            .bind(&user.sekolah_id)
            .bind(&s.id)
            .bind(rombel_id)
            .bind(&ta_id)
            .bind(semester)
            .bind(tanggal)
            .bind(status)
            .bind(non_empty(&keterangan))
            .bind(sumber)
            .bind(&jadwal_id)
            .bind(&guru_id)
            .bind(&user.user_id)
            .bind(&user.nama)
            .bind(now_str())
            .bind(now_str())
            .execute(&st.db.pool)
            .await;
        }
        saved += 1;
        if status == "Alpa" {
            let crows = sqlx::query(&st.db.q(
                "SELECT COUNT(*) AS c FROM absensi WHERE siswa_id = $1 AND status = 'Alpa' AND sumber = 'Harian' AND tanggal >= $2",
            ))
            .bind(&s.id)
            .bind(&month_start)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let cnt = crows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
            if cnt >= 3 {
                super::notify_role(
                    &st.db,
                    &user.sekolah_id,
                    "guru_bk",
                    "Alpa berulang",
                    &format!("{} telah alpa {} kali bulan ini dan perlu perhatian BK.", s.nama, cnt),
                )
                .await;
            }
        }
    }
    Ok(saved)
}

pub async fn harian_save(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(fields): Form<HashMap<String, String>>,
) -> Response {
    let tanggal = fields
        .get("tanggal")
        .cloned()
        .unwrap_or_else(crate::db::today_str);
    let rombel_id = fields.get("rombel_id").cloned().unwrap_or_default();
    if rombel_id.is_empty() {
        return redirect_to("/absensi?msg=Pilih+rombel+terlebih+dahulu");
    }
    if user.is_wali() && user.rombel_id.as_deref() != Some(rombel_id.as_str()) {
        return forbidden();
    }
    match save_core(&st, &user, &tanggal, &rombel_id, "Harian", None, None, &fields).await {
        Ok(n) => {
            audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "simpan_absensi", "absensi", &rombel_id, &format!("{} baris pada {}", n, tanggal)).await;
            redirect_to(&format!(
                "/absensi?tanggal={}&rombel_id={}&msg=Absensi+tersimpan+({}+siswa)",
                tanggal, rombel_id, n
            ))
        }
        Err(e) => redirect_to(&format!(
            "/absensi?tanggal={}&rombel_id={}&msg={}",
            tanggal,
            rombel_id,
            e.replace(' ', "+")
        )),
    }
}

// ---------- Portal mengajar guru (absensi per JP) ----------

fn hari_ini() -> i64 {
    use chrono::Datelike;
    crate::db::now_local().weekday().num_days_from_monday() as i64 + 1
}

async fn my_guru_id(st: &AppState, user: &AuthUser) -> Option<String> {
    super::guru_of_user(&st.db, &user.user_id).await
}

pub async fn mengajar_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let gid = match my_guru_id(&st, &user).await {
        Some(v) => v,
        None => {
            return err_response(
                StatusCode::FORBIDDEN,
                "Akun Anda belum tertaut ke data guru. Hubungi Tata Usaha untuk menautkan akun ke data GTK Anda.",
            )
        }
    };
    let grows = sqlx::query(&st.db.q("SELECT nama FROM guru WHERE id = $1"))
        .bind(&gid)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let guru_nama = grows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "nama"))
        .unwrap_or_default();
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&crate::db::today_str());
    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, m.nama AS mapel_nama, r.nama AS rombel_nama, g.nama AS guru_nama \
         FROM jadwal_pelajaran j \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru g ON g.id = j.guru_id \
         WHERE j.guru_id = $1 AND j.tahun_ajaran_id = $2 AND j.semester = $3 AND j.hari = $4 \
         ORDER BY j.jp_mulai",
    ))
    .bind(&gid)
    .bind(&ta_id)
    .bind(semester)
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
                hari_label: hari_nama(j.hari),
                jp_label: format!("JP {}-{}", j.jp_mulai, j.jp_selesai),
                mapel_nama: j.mapel_nama.clone(),
                rombel_nama: j.rombel_nama.clone(),
                ruang: j.ruang.clone(),
            }
        })
        .collect();
    let prows = sqlx::query(&st.db.q(
        "SELECT p.id AS id, ta.nama AS tahun_ajaran_nama, p.semester AS semester, \
         m.nama AS mapel_nama, r.nama AS rombel_nama, p.jp_per_minggu AS jp_per_minggu, \
         p.sk_nomor AS sk_nomor, p.keterangan AS keterangan \
         FROM penugasan_mengajar p \
         LEFT JOIN tahun_ajaran ta ON ta.id = p.tahun_ajaran_id \
         LEFT JOIN mapel m ON m.id = p.mapel_id \
         LEFT JOIN rombel r ON r.id = p.rombel_id \
         WHERE p.guru_id = $1 AND p.tahun_ajaran_id = $2 ORDER BY p.semester, r.nama",
    ))
    .bind(&gid)
    .bind(&ta_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let penugasan: Vec<PenugasanView> = prows
        .iter()
        .map(|r| {
            let p = Penugasan::from_row(r);
            PenugasanView {
                id: p.id.clone(),
                ta_nama: p.tahun_ajaran_nama.clone(),
                semester: p.semester.clone(),
                mapel_nama: p.mapel_nama.clone(),
                rombel_nama: p.rombel_nama.clone(),
                jp: p.jp_per_minggu,
                sk_nomor: p.sk_nomor.clone(),
            }
        })
        .collect();
    html_response(MengajarTemplate {
        shell: shell_for(&st.db, &user, "Mengajar Saya", flash_of(&params)).await,
        guru_nama,
        jadwal_hari_ini,
        penugasan,
    })
}

async fn load_my_jadwal(
    st: &AppState,
    user: &AuthUser,
    jadwal_id: &str,
) -> Option<(String, String, String)> {
    // (rombel_id, guru_id, label)
    let gid = my_guru_id(st, user).await?;
    let rows = sqlx::query(&st.db.q(
        "SELECT rombel_id, guru_id FROM jadwal_pelajaran WHERE id = $1 AND guru_id = $2 AND sekolah_id = $3",
    ))
    .bind(jadwal_id)
    .bind(&gid)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| {
        (
            crate::db::col_s(&r, "rombel_id"),
            crate::db::col_s(&r, "guru_id"),
            String::new(),
        )
    })
}

pub async fn mengajar_detail(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(jadwal_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let (rombel_id, _, _) = match load_my_jadwal(&st, &user, &jadwal_id).await {
        Some(v) => v,
        None => return forbidden(),
    };
    let tanggal = params
        .get("tanggal")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(crate::db::today_str);
    let siswa = siswa_of_rombel(&st, &user.sekolah_id, &rombel_id).await;
    let existing = existing_status(&st, &tanggal, &rombel_id, "JP", Some(&jadwal_id)).await;
    let (ta_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = semester_of_date(&tanggal);
    let terkunci = is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, semester, &rombel_id).await;
    html_response(AbsensiTemplate {
        shell: shell_for(&st.db, &user, "Absensi Per JP", flash_of(&params)).await,
        tanggal: tanggal.clone(),
        rombel_id: rombel_id.clone(),
        rombel_options: Vec::new(),
        rows: rows_view(&siswa, &existing),
        sumber_label: "JP".to_string(),
        jadwal_id: Some(jadwal_id.clone()),
        bisa_simpan: !terkunci || user.is_tu() || user.is_kepsek(),
        terkunci,
    })
}

pub async fn mengajar_save(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(jadwal_id): Path<String>,
    Form(fields): Form<HashMap<String, String>>,
) -> Response {
    let (rombel_id, guru_id, _) = match load_my_jadwal(&st, &user, &jadwal_id).await {
        Some(v) => v,
        None => return forbidden(),
    };
    let tanggal = fields
        .get("tanggal")
        .cloned()
        .unwrap_or_else(crate::db::today_str);
    match save_core(
        &st,
        &user,
        &tanggal,
        &rombel_id,
        "JP",
        Some(jadwal_id.clone()),
        Some(guru_id),
        &fields,
    )
    .await
    {
        Ok(n) => {
            audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "simpan_absensi_jp", "absensi", &jadwal_id, &format!("{} baris pada {}", n, tanggal)).await;
            redirect_to(&format!(
                "/mengajar/{}?tanggal={}&msg=Absensi+JP+tersimpan",
                jadwal_id, tanggal
            ))
        }
        Err(e) => redirect_to(&format!(
            "/mengajar/{}?tanggal={}&msg={}",
            jadwal_id,
            tanggal,
            e.replace(' ', "+")
        )),
    }
}

// Dipakai rapor bila siswa perlu dimuat cepat (re-export kecil).
pub async fn siswa_by_id_for_rapor(st: &AppState, user: &AuthUser, id: &str) -> Option<Siswa> {
    load_siswa(&st.db, &user.sekolah_id, id).await
}
