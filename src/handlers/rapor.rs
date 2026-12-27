use super::{
    can_view_siswa, detail_view, err_response, flash_of, guru_assigned, html_response,
    is_locked_rapor, kelulusan_of, load_sekolah, load_siswa, non_empty, pkl_of, redirect_to,
    semester_of_date, ta_aktif, ukk_of, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{nilai_label, predikat_dari, Nilai, RekapSemester, Siswa, SISWA_SELECT};
use crate::views::{
    shell_for, NilaiView, Opt, RaporListTemplate, RaporPrintTemplate, RaporRow, RekapView,
    TranskripMapel, TranskripTemplate,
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

pub async fn nilai_rows_of(
    db: &crate::db::Db,
    sekolah_id: &str,
    siswa_id: &str,
    ta_id: Option<&str>,
    semester: Option<&str>,
) -> Vec<Nilai> {
    let mut binds: Vec<BV> = vec![BV::S(sekolah_id.to_string()), BV::S(siswa_id.to_string())];
    let mut conds: Vec<String> = vec![
        "n.sekolah_id = $1".to_string(),
        "n.siswa_id = $2".to_string(),
    ];
    if let Some(ta) = ta_id.filter(|s| !s.is_empty()) {
        binds.push(BV::S(ta.to_string()));
        conds.push(format!("n.tahun_ajaran_id = ${}", binds.len()));
    }
    if let Some(sm) = semester.filter(|s| !s.is_empty()) {
        binds.push(BV::S(sm.to_string()));
        conds.push(format!("n.semester = ${}", binds.len()));
    }
    let sql = format!(
        "SELECT n.*, m.nama AS mapel_nama, g.nama AS guru_nama, ta.nama AS tahun_ajaran_nama \
         FROM nilai n \
         LEFT JOIN mapel m ON m.id = n.mapel_id \
         LEFT JOIN guru g ON g.id = n.guru_id \
         LEFT JOIN tahun_ajaran ta ON ta.id = n.tahun_ajaran_id \
         WHERE {} ORDER BY m.nama, n.komponen",
        conds.join(" AND ")
    );
    let rows = sqlx::query(&db.q(&sql))
        .with_args(&binds)
        .fetch_all(&db.pool)
        .await
        .unwrap_or_default();
    rows.iter().map(Nilai::from_row).collect()
}

pub async fn nilai_views(
    st: &AppState,
    user: &AuthUser,
    s: &Siswa,
    rows: Vec<Nilai>,
) -> Vec<NilaiView> {
    let mut out: Vec<NilaiView> = Vec::new();
    for n in rows {
        let locked = is_locked_rapor(
            &st.db,
            &user.sekolah_id,
            &n.ta_id,
            &n.semester,
            &s.rombel_id,
        )
        .await;
        let assigned = if user.is_tu() {
            None
        } else {
            guru_assigned(
                &st.db,
                &user.user_id,
                &n.mapel_id,
                &s.rombel_id,
                &n.ta_id,
                &n.semester,
            )
            .await
        };
        let can_edit = if locked {
            user.is_tu() || user.is_kepsek()
        } else {
            user.is_tu() || assigned.is_some()
        };
        out.push(NilaiView {
            id: n.id.clone(),
            mapel_nama: n.mapel_nama.clone(),
            komponen: n.komponen.clone(),
            nilai_label: nilai_label(n.nilai_x100),
            predikat: n.predikat.clone(),
            deskripsi: n.deskripsi.clone(),
            guru_nama: n.guru_nama.clone(),
            ta_nama: n.tahun_ajaran_nama.clone(),
            semester: n.semester.clone(),
            can_edit,
            terkunci: locked,
        });
    }
    out
}

pub async fn rata_rata_siswa(
    db: &crate::db::Db,
    sekolah_id: &str,
    siswa_id: &str,
    ta_id: &str,
    semester: &str,
) -> (i64, i64) {
    let rows = sqlx::query(&db.q(
        "SELECT COALESCE(SUM(nilai_x100),0) AS s, COUNT(*) AS c FROM nilai \
         WHERE sekolah_id = $1 AND siswa_id = $2 AND tahun_ajaran_id = $3 AND semester = $4",
    ))
    .bind(sekolah_id)
    .bind(siswa_id)
    .bind(ta_id)
    .bind(semester)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    match rows.into_iter().next() {
        Some(r) => {
            let sum = col_i(&r, "s");
            let cnt = col_i(&r, "c");
            if cnt > 0 {
                ((sum + cnt / 2) / cnt, cnt)
            } else {
                (0, 0)
            }
        }
        None => (0, 0),
    }
}

pub async fn absensi_counts(
    db: &crate::db::Db,
    sekolah_id: &str,
    siswa_id: &str,
    ta_id: &str,
    semester: &str,
) -> (i64, i64, i64, i64) {
    let rows = sqlx::query(&db.q(
        "SELECT \
         COALESCE(SUM(CASE WHEN status = 'Hadir' THEN 1 ELSE 0 END),0) AS h, \
         COALESCE(SUM(CASE WHEN status = 'Izin' THEN 1 ELSE 0 END),0) AS i, \
         COALESCE(SUM(CASE WHEN status = 'Sakit' THEN 1 ELSE 0 END),0) AS sk, \
         COALESCE(SUM(CASE WHEN status = 'Alpa' THEN 1 ELSE 0 END),0) AS a \
         FROM absensi WHERE sekolah_id = $1 AND siswa_id = $2 AND tahun_ajaran_id = $3 AND semester = $4 AND sumber = 'Harian'",
    ))
    .bind(sekolah_id)
    .bind(siswa_id)
    .bind(ta_id)
    .bind(semester)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    match rows.into_iter().next() {
        Some(r) => (
            col_i(&r, "h"),
            col_i(&r, "i"),
            col_i(&r, "sk"),
            col_i(&r, "a"),
        ),
        None => (0, 0, 0, 0),
    }
}

async fn catatan_wali_latest(
    db: &crate::db::Db,
    siswa_id: &str,
    semester: &str,
) -> String {
    let rows = sqlx::query(&db.q(
        "SELECT catatan FROM catatan_wali WHERE siswa_id = $1 AND semester = $2 ORDER BY tanggal DESC, created_at DESC LIMIT 1",
    ))
    .bind(siswa_id)
    .bind(semester)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "catatan"))
        .unwrap_or_default()
}

async fn rekap_of(
    db: &crate::db::Db,
    siswa_id: &str,
    ta_id: &str,
    semester: &str,
) -> Option<RekapSemester> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM rekap_semester WHERE siswa_id = $1 AND tahun_ajaran_id = $2 AND semester = $3 LIMIT 1",
    ))
    .bind(siswa_id)
    .bind(ta_id)
    .bind(semester)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| RekapSemester::from_row(&r))
}

// ---------- Halaman rapor per rombel ----------

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu()
        || user.is_kepsek()
        || user.is_wakasis()
        || user.is_wali()
        || user.role == "guru")
    {
        return forbidden();
    }
    let (ta_default, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let ta_id = params
        .get("ta")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or(ta_default);
    let semester = params
        .get("semester")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| semester_of_date(&crate::db::today_str()).to_string());

    let all_rombel = crate::handlers::guru::rombel_options(&st, &user.sekolah_id).await;
    let rombel_options: Vec<Opt> = if user.is_wali() {
        match &user.rombel_id {
            Some(rid) => all_rombel
                .into_iter()
                .filter(|o| &o.id == rid)
                .collect::<Vec<_>>(),
            None => Vec::new(),
        }
    } else {
        all_rombel
    };
    let rombel_id = if user.is_wali() {
        user.rombel_id.clone().unwrap_or_default()
    } else {
        params
            .get("rombel_id")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| rombel_options.first().map(|o| o.id.clone()).unwrap_or_default())
    };

    let binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(rombel_id.clone()),
    ];
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND s.rombel_id = $2 AND s.status = 'Aktif' ORDER BY s.nama",
        SISWA_SELECT
    );
    let srows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let mut out: Vec<RaporRow> = Vec::new();
    for r in &srows {
        let s = Siswa::from_row(r);
        let (rata, cnt) = rata_rata_siswa(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
        let terbit = rekap_of(&st.db, &s.id, &ta_id, &semester).await.is_some();
        out.push(RaporRow {
            siswa_id: s.id.clone(),
            nama: s.nama.clone(),
            nomor_induk: s.nomor_induk.clone(),
            rata_label: if cnt > 0 { nilai_label(rata) } else { "-".to_string() },
            jumlah_nilai: cnt,
            terbit,
        });
    }
    let terkunci = is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, &semester, &rombel_id).await;
    let wali_own = user.is_wali() && user.rombel_id.as_deref() == Some(rombel_id.as_str());
    let can_lock = (wali_own || user.is_tu() || user.is_kepsek()) && !terkunci && !rombel_id.is_empty();

    html_response(RaporListTemplate {
        shell: shell_for(&st.db, &user, "E-Rapor per Rombel", flash_of(&params)).await,
        rombel_options,
        ta_options: crate::handlers::guru::ta_options(&st, &user.sekolah_id).await,
        rombel_id,
        ta_id,
        semester,
        rows: out,
        terkunci,
        can_lock,
        can_unlock: (user.is_tu() || user.is_kepsek()) && terkunci,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KunciForm {
    pub rombel_id: String,
    pub ta_id: String,
    pub semester: String,
}

pub async fn kunci(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<KunciForm>,
) -> Response {
    let wali_own =
        user.is_wali() && user.rombel_id.as_deref() == Some(f.rombel_id.trim());
    if !(wali_own || user.is_tu() || user.is_kepsek()) {
        return forbidden();
    }
    let rombel_id = f.rombel_id.trim().to_string();
    let ta_id = f.ta_id.trim().to_string();
    let semester = f.semester.trim().to_string();
    if rombel_id.is_empty() || ta_id.is_empty() || semester.is_empty() {
        return redirect_to("/rapor?msg=Data+kunci+tidak+lengkap");
    }
    if is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, &semester, &rombel_id).await {
        return redirect_to("/rapor?msg=Semester+rombel+ini+sudah+terkunci");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO kunci_rapor (id, sekolah_id, tahun_ajaran_id, semester, rombel_id, dikunci_oleh, dikunci_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(&rombel_id)
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;

    let binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(rombel_id.clone()),
    ];
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND s.rombel_id = $2 AND s.status = 'Aktif' ORDER BY s.nama",
        SISWA_SELECT
    );
    let srows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();

    let mut snap_siswa: Vec<serde_json::Value> = Vec::new();
    let (mut tot_h, mut tot_i, mut tot_s, mut tot_a) = (0i64, 0i64, 0i64, 0i64);
    let mut rata_sum: i64 = 0;
    let mut rata_cnt: i64 = 0;
    for r in &srows {
        let s = Siswa::from_row(r);
        let (rata, cnt) = rata_rata_siswa(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
        let (h, i, sk, a) = absensi_counts(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await;
        tot_h += h;
        tot_i += i;
        tot_s += sk;
        tot_a += a;
        if cnt > 0 {
            rata_sum += rata;
            rata_cnt += 1;
        }
        let total_hadir_hari = h + i + sk + a;
        let predikat_sikap = if total_hadir_hari == 0 {
            "Belum Dinilai".to_string()
        } else {
            let pct = h * 100 / total_hadir_hari;
            if pct >= 90 {
                "Sangat Baik".to_string()
            } else if pct >= 75 {
                "Baik".to_string()
            } else {
                "Cukup".to_string()
            }
        };
        let catatan = catatan_wali_latest(&st.db, &s.id, &semester).await;
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO rekap_semester (id, sekolah_id, siswa_id, tahun_ajaran_id, semester, rata_rata_x100, hadir, izin, sakit, alpa, predikat_sikap, catatan_wali, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        ))
        .bind(new_id())
        .bind(&user.sekolah_id)
        .bind(&s.id)
        .bind(&ta_id)
        .bind(&semester)
        .bind(rata)
        .bind(h)
        .bind(i)
        .bind(sk)
        .bind(a)
        .bind(predikat_sikap)
        .bind(&catatan)
        .bind(now_str())
        .execute(&st.db.pool)
        .await;
        snap_siswa.push(serde_json::json!({
            "id": s.id, "nama": s.nama, "nomor_induk": s.nomor_induk,
            "rata": rata, "hadir": h, "izin": i, "sakit": sk, "alpa": a
        }));
    }
    // Pengampu rombel dari penugasan mengajar.
    let prows = sqlx::query(&st.db.q(
        "SELECT m.nama AS mapel_nama, g.nama AS guru_nama, p.jp_per_minggu AS jp \
         FROM penugasan_mengajar p \
         LEFT JOIN mapel m ON m.id = p.mapel_id \
         LEFT JOIN guru g ON g.id = p.guru_id \
         WHERE p.rombel_id = $1 AND p.tahun_ajaran_id = $2 AND p.semester = $3 ORDER BY m.nama",
    ))
    .bind(&rombel_id)
    .bind(&ta_id)
    .bind(&semester)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let pengampu: Vec<serde_json::Value> = prows
        .iter()
        .map(|r| {
            serde_json::json!({
                "mapel": crate::db::col_so(r, "mapel_nama").unwrap_or_default(),
                "guru": crate::db::col_so(r, "guru_nama").unwrap_or_default(),
                "jp": col_i(r, "jp"),
            })
        })
        .collect();
    let rata_kelas = if rata_cnt > 0 { rata_sum / rata_cnt } else { 0 };
    let snapshot = serde_json::json!({
        "siswa": snap_siswa,
        "pengampu": pengampu,
        "absensi_total": {"hadir": tot_h, "izin": tot_i, "sakit": tot_s, "alpa": tot_a},
        "rata_kelas_x100": rata_kelas,
    })
    .to_string();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO rombel_snapshot (id, sekolah_id, rombel_id, tahun_ajaran_id, semester, data_json, dibuat_oleh, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&rombel_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(snapshot)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "kunci_rapor", "rombel", &rombel_id, &format!("Semester {} dikunci", semester)).await;
    super::notify_role(&st.db, &user.sekolah_id, "kepsek", "Rapor terbit", &format!("Rapor semester {} rombel telah dikunci dan diterbitkan.", semester)).await;
    redirect_to(&format!(
        "/rapor?rombel_id={}&ta={}&semester={}&msg=Rapor+rombel+berhasil+terbit+(terkunci)",
        rombel_id, ta_id, semester
    ))
}

pub async fn buka_kunci(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<KunciForm>,
) -> Response {
    if !(user.is_tu() || user.is_kepsek()) {
        return forbidden();
    }
    let rombel_id = f.rombel_id.trim().to_string();
    let ta_id = f.ta_id.trim().to_string();
    let semester = f.semester.trim().to_string();
    let _ = sqlx::query(&st.db.q(
        "DELETE FROM rekap_semester WHERE tahun_ajaran_id = $1 AND semester = $2 AND siswa_id IN (SELECT id FROM siswa WHERE rombel_id = $3 AND sekolah_id = $4)",
    ))
    .bind(&ta_id)
    .bind(&semester)
    .bind(&rombel_id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "DELETE FROM rombel_snapshot WHERE rombel_id = $1 AND tahun_ajaran_id = $2 AND semester = $3 AND sekolah_id = $4",
    ))
    .bind(&rombel_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "DELETE FROM kunci_rapor WHERE sekolah_id = $1 AND tahun_ajaran_id = $2 AND semester = $3 AND rombel_id = $4",
    ))
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(&rombel_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "buka_kunci_rapor", "rombel", &rombel_id, &format!("Kunci semester {} dibuka", semester)).await;
    redirect_to(&format!(
        "/rapor?rombel_id={}&ta={}&semester={}&msg=Kunci+rapor+dibuka",
        rombel_id, ta_id, semester
    ))
}

async fn can_view_rapor(st: &AppState, user: &AuthUser, s: &Siswa) -> bool {
    if user.is_tu() || user.is_kepsek() || user.is_wakasis() || user.is_bk() {
        return true;
    }
    if user.siswa_id.as_deref() == Some(s.id.as_str()) {
        return true;
    }
    if user.role == "orang_tua" {
        let rrows = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM relasi_orang_tua WHERE user_id = $1 AND siswa_id = $2",
        ))
        .bind(&user.user_id)
        .bind(&s.id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if rrows.into_iter().next().map(|r| col_i(&r, "c") > 0).unwrap_or(false) {
            return true;
        }
    }
    if can_view_siswa(user, s) {
        return true;
    }
    // Guru pengampu yang mengajar rombel siswa ini.
    let rows = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM penugasan_mengajar p JOIN guru g ON g.id = p.guru_id \
         WHERE g.user_id = $1 AND p.rombel_id = $2",
    ))
    .bind(&user.user_id)
    .bind(&s.rombel_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| col_i(&r, "c") > 0).unwrap_or(false)
}

pub async fn print_rapor(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if !can_view_rapor(&st, &user, &s).await {
        return forbidden();
    }
    let (ta_default, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let ta_id = params.get("ta").cloned().filter(|x| !x.is_empty()).unwrap_or(ta_default);
    let semester = params
        .get("semester")
        .cloned()
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| semester_of_date(&crate::db::today_str()).to_string());
    let tarows = sqlx::query(&st.db.q("SELECT nama FROM tahun_ajaran WHERE id = $1"))
        .bind(&ta_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let ta_nama = tarows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "nama"))
        .unwrap_or_default();
    let rows = nilai_rows_of(&st.db, &user.sekolah_id, &s.id, Some(&ta_id), Some(&semester)).await;
    let nviews = nilai_views(&st, &user, &s, rows).await;
    let rekap = rekap_of(&st.db, &s.id, &ta_id, &semester).await;
    let (h, i, sk, a) = if let Some(r) = &rekap {
        (r.hadir, r.izin, r.sakit, r.alpa)
    } else {
        absensi_counts(&st.db, &user.sekolah_id, &s.id, &ta_id, &semester).await
    };
    let catatan_latest = if let Some(r) = &rekap {
        if r.catatan_wali.trim().is_empty() {
            catatan_wali_latest(&st.db, &s.id, &semester).await
        } else {
            r.catatan_wali.clone()
        }
    } else {
        catatan_wali_latest(&st.db, &s.id, &semester).await
    };
    html_response(RaporPrintTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        siswa: detail_view(&s, &user),
        ta_nama,
        semester: semester.clone(),
        is_snapshot: rekap.is_some(),
        nilai_rows: nviews,
        rekap: rekap.as_ref().map(|r| RekapView {
            hadir: r.hadir,
            izin: r.izin,
            sakit: r.sakit,
            alpa: r.alpa,
            rata_label: nilai_label(r.rata_rata_x100),
            predikat_sikap: r.predikat_sikap.clone(),
            catatan_wali: r.catatan_wali.clone(),
        }),
        hadir: h,
        izin: i,
        sakit: sk,
        alpa: a,
        catatan_wali_latest: catatan_latest,
        tanggal_cetak: crate::db::today_str(),
    })
}

pub async fn transkrip(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if !can_view_rapor(&st, &user, &s).await {
        return forbidden();
    }
    let rows = nilai_rows_of(&st.db, &user.sekolah_id, &s.id, None, None).await;
    let mut groups: Vec<(String, i64, i64)> = Vec::new(); // (mapel, sum, count)
    for n in &rows {
        if let Some(g) = groups.iter_mut().find(|g| g.0 == n.mapel_nama) {
            g.1 += n.nilai_x100;
            g.2 += 1;
        } else {
            groups.push((n.mapel_nama.clone(), n.nilai_x100, 1));
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    let per_mapel: Vec<TranskripMapel> = groups
        .iter()
        .map(|(nama, sum, cnt)| {
            let rata = if *cnt > 0 { (sum + cnt / 2) / cnt } else { 0 };
            TranskripMapel {
                mapel_nama: nama.clone(),
                rata_label: nilai_label(rata),
                predikat: predikat_dari(rata).to_string(),
            }
        })
        .collect();
    html_response(TranskripTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        siswa: detail_view(&s, &user),
        per_mapel,
        pkl_rows: pkl_of(&st.db, &s.id).await,
        ukk_rows: ukk_of(&st.db, &s.id).await,
        kelulusan: kelulusan_of(&st.db, &s.id).await,
        tanggal_cetak: crate::db::today_str(),
    })
}

pub async fn export_erapor(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_kepsek() || user.is_wakasis() || user.is_wali()) {
        return forbidden();
    }
    let (ta_default, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let ta_id = params.get("ta").cloned().filter(|x| !x.is_empty()).unwrap_or(ta_default);
    let semester = params
        .get("semester")
        .cloned()
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| semester_of_date(&crate::db::today_str()).to_string());
    let mut binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(ta_id.clone()),
        BV::S(semester.clone()),
    ];
    let mut conds: Vec<String> = vec![
        "n.sekolah_id = $1".to_string(),
        "n.tahun_ajaran_id = $2".to_string(),
        "n.semester = $3".to_string(),
    ];
    if user.is_wali() {
        if let Some(rid) = &user.rombel_id {
            binds.push(BV::S(rid.clone()));
            conds.push(format!("s.rombel_id = ${}", binds.len()));
        }
    }
    let sql = format!(
        "SELECT s.nisn AS nisn, s.nama AS nama, r.nama AS rombel_nama, m.nama AS mapel_nama, \
         n.komponen AS komponen, n.nilai_x100 AS nilai_x100, n.predikat AS predikat \
         FROM nilai n \
         JOIN siswa s ON s.id = n.siswa_id \
         LEFT JOIN mapel m ON m.id = n.mapel_id \
         LEFT JOIN rombel r ON r.id = s.rombel_id \
         WHERE {} ORDER BY s.nama, m.nama, n.komponen",
        conds.join(" AND ")
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let esc = |s: &str| -> String {
        if s.contains(',') || s.contains('"') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = String::from("nisn,nama,rombel,mapel,komponen,nilai,predikat,semester,tahun_ajaran_id\n");
    for r in &rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            esc(&crate::db::col_s(r, "nisn")),
            esc(&crate::db::col_s(r, "nama")),
            esc(&crate::db::col_so(r, "rombel_nama").unwrap_or_default()),
            esc(&crate::db::col_so(r, "mapel_nama").unwrap_or_default()),
            esc(&crate::db::col_s(r, "komponen")),
            nilai_label(col_i(r, "nilai_x100")),
            esc(&crate::db::col_s(r, "predikat")),
            esc(&semester),
            esc(&ta_id),
        ));
    }
    let mut resp = Response::new(Body::from(out));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_static("attachment; filename=\"ekspor-erapor.csv\""),
    );
    resp.into_response()
}

// ---------- CRUD nilai ----------

fn parse_nilai(s: &str) -> Option<i64> {
    let t = s.trim().replace(',', ".");
    let v: f64 = t.parse().ok()?;
    if v < 0.0 || v > 100.0 {
        return None;
    }
    Some((v * 100.0).round() as i64)
}

fn detail_redirect(id: &str, msg: &str) -> Response {
    redirect_to(&format!("/siswa/{}?msg={}", id, msg.replace(' ', "+")))
}

async fn log_perubahan(
    st: &AppState,
    user: &AuthUser,
    nilai_id: &str,
    siswa_id: &str,
    lama: i64,
    baru: i64,
    alasan: &str,
) {
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO perubahan_nilai_log (id, sekolah_id, nilai_id, siswa_id, diubah_oleh, nilai_lama, nilai_baru, alasan, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(nilai_id)
    .bind(siswa_id)
    .bind(&user.nama)
    .bind(lama)
    .bind(baru)
    .bind(alasan)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NilaiForm {
    pub tahun_ajaran_id: String,
    pub semester: String,
    pub mapel_id: String,
    pub guru_id: String,
    pub komponen: String,
    pub nilai: String,
    pub predikat: String,
    pub deskripsi: String,
    pub alasan: String,
}

pub async fn add_nilai(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<NilaiForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    if s.locked() {
        return detail_redirect(&s.id, "Buku+induk+terkunci,+tidak+dapat+menambah+nilai");
    }
    let ta_id = match non_empty(&f.tahun_ajaran_id) {
        Some(v) => v,
        None => ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default().0,
    };
    let semester = non_empty(&f.semester)
        .unwrap_or_else(|| semester_of_date(&crate::db::today_str()).to_string());
    let locked = is_locked_rapor(&st.db, &user.sekolah_id, &ta_id, &semester, &s.rombel_id).await;

    let guru_id: String = if user.is_tu() {
        match non_empty(&f.guru_id) {
            Some(g) => g,
            None => return detail_redirect(&s.id, "Pilih+guru+pengampu+terlebih+dahulu"),
        }
    } else {
        match guru_assigned(&st.db, &user.user_id, f.mapel_id.trim(), &s.rombel_id, &ta_id, &semester).await {
            Some(g) => g,
            None => {
                return detail_redirect(
                    &s.id,
                    "Anda+tidak+ditugaskan+mengampu+mapel+ini+untuk+kelas+siswa+tersebut",
                )
            }
        }
    };
    if locked {
        if !(user.is_tu() || user.is_kepsek()) {
            return detail_redirect(&s.id, "Semester+terkunci.+Perubahan+hanya+oleh+TU/Kepala+Sekolah+disertai+alasan.");
        }
        if f.alasan.trim().is_empty() {
            return detail_redirect(&s.id, "Semester+terkunci:+alasan+perubahan+wajib+diisi.");
        }
    }
    let nilai_x100 = match parse_nilai(&f.nilai) {
        Some(v) => v,
        None => return detail_redirect(&s.id, "Nilai+harus+angka+0-100"),
    };
    if f.mapel_id.trim().is_empty() {
        return detail_redirect(&s.id, "Pilih+mata+pelajaran");
    }
    let predikat = {
        let p = f.predikat.trim().to_string();
        if p.is_empty() {
            predikat_dari(nilai_x100).to_string()
        } else {
            p
        }
    };
    let nid = new_id();
    let res = sqlx::query(&st.db.q(
        "INSERT INTO nilai (id, sekolah_id, siswa_id, tahun_ajaran_id, semester, mapel_id, guru_id, komponen, nilai_x100, predikat, deskripsi, dicatat_oleh_user, dicatat_oleh_nama, created_at, updated_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
    ))
    .bind(&nid)
    .bind(&user.sekolah_id)
    .bind(&s.id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(f.mapel_id.trim())
    .bind(&guru_id)
    .bind(non_empty(&f.komponen).unwrap_or_else(|| "Sumatif".to_string()))
    .bind(nilai_x100)
    .bind(&predikat)
    .bind(non_empty(&f.deskripsi))
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    if res.is_err() {
        return detail_redirect(&s.id, "Gagal+menyimpan+nilai+(cek+mapel/guru)");
    }
    if locked {
        log_perubahan(&st, &user, &nid, &s.id, 0, nilai_x100, f.alasan.trim()).await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_nilai", "siswa", &s.id, &format!("komponen {}", f.komponen)).await;
    detail_redirect(&s.id, "Nilai ditambahkan")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NilaiEditForm {
    pub nilai: String,
    pub predikat: String,
    pub deskripsi: String,
    pub alasan: String,
}

async fn load_nilai_row(st: &AppState, user: &AuthUser, nilai_id: &str) -> Option<Nilai> {
    let rows = sqlx::query(&st.db.q(
        "SELECT n.*, m.nama AS mapel_nama, g.nama AS guru_nama, ta.nama AS tahun_ajaran_nama \
         FROM nilai n LEFT JOIN mapel m ON m.id = n.mapel_id \
         LEFT JOIN guru g ON g.id = n.guru_id \
         LEFT JOIN tahun_ajaran ta ON ta.id = n.tahun_ajaran_id \
         WHERE n.id = $1 AND n.sekolah_id = $2",
    ))
    .bind(nilai_id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| Nilai::from_row(&r))
}

async fn siswa_of_nilai(st: &AppState, user: &AuthUser, nilai_id: &str) -> Option<Siswa> {
    let rows = sqlx::query(&st.db.q("SELECT siswa_id FROM nilai WHERE id = $1"))
        .bind(nilai_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let sid = rows.into_iter().next().map(|r| crate::db::col_s(&r, "siswa_id"))?;
    load_siswa(&st.db, &user.sekolah_id, &sid).await
}

pub async fn update_nilai(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<NilaiEditForm>,
) -> Response {
    let n = match load_nilai_row(&st, &user, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Nilai tidak ditemukan."),
    };
    let s = match siswa_of_nilai(&st, &user, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    let locked = is_locked_rapor(&st.db, &user.sekolah_id, &n.ta_id, &n.semester, &s.rombel_id).await;
    if locked {
        if !(user.is_tu() || user.is_kepsek()) {
            return detail_redirect(&s.id, "Semester+terkunci.+Perubahan+hanya+oleh+TU/Kepala+Sekolah.");
        }
        if f.alasan.trim().is_empty() {
            return detail_redirect(&s.id, "Semester+terkunci:+alasan+perubahan+wajib+diisi.");
        }
    } else if !user.is_tu() {
        let assigned = guru_assigned(&st.db, &user.user_id, &n.mapel_id, &s.rombel_id, &n.ta_id, &n.semester).await;
        if assigned.is_none() {
            return detail_redirect(&s.id, "Anda+tidak+berhak+mengubah+nilai+ini.");
        }
    }
    let baru = match parse_nilai(&f.nilai) {
        Some(v) => v,
        None => return detail_redirect(&s.id, "Nilai+harus+angka+0-100"),
    };
    let predikat = {
        let p = f.predikat.trim().to_string();
        if p.is_empty() {
            predikat_dari(baru).to_string()
        } else {
            p
        }
    };
    let _ = sqlx::query(&st.db.q(
        "UPDATE nilai SET nilai_x100 = $1, predikat = $2, deskripsi = $3, updated_at = $4 WHERE id = $5",
    ))
    .bind(baru)
    .bind(&predikat)
    .bind(non_empty(&f.deskripsi))
    .bind(now_str())
    .bind(&id)
    .execute(&st.db.pool)
    .await;
    if locked || user.is_tu() {
        log_perubahan(&st, &user, &id, &s.id, n.nilai_x100, baru, f.alasan.trim()).await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ubah_nilai", "siswa", &s.id, &format!("{} -> {}", nilai_label(n.nilai_x100), nilai_label(baru))).await;
    detail_redirect(&s.id, "Nilai diperbarui")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NilaiHapusForm {
    pub alasan: String,
}

pub async fn delete_nilai(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<NilaiHapusForm>,
) -> Response {
    let n = match load_nilai_row(&st, &user, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Nilai tidak ditemukan."),
    };
    let s = match siswa_of_nilai(&st, &user, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Siswa tidak ditemukan."),
    };
    let locked = is_locked_rapor(&st.db, &user.sekolah_id, &n.ta_id, &n.semester, &s.rombel_id).await;
    if locked {
        if !(user.is_tu() || user.is_kepsek()) || f.alasan.trim().is_empty() {
            return detail_redirect(&s.id, "Semester+terkunci:+penghapusan+hanya+TU/Kepala+Sekolah+disertai+alasan.");
        }
    } else if !user.is_tu()
        && guru_assigned(&st.db, &user.user_id, &n.mapel_id, &s.rombel_id, &n.ta_id, &n.semester).await.is_none()
    {
        return detail_redirect(&s.id, "Anda+tidak+berhak+menghapus+nilai+ini.");
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM nilai WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    if locked {
        log_perubahan(&st, &user, &id, &s.id, n.nilai_x100, 0, f.alasan.trim()).await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_nilai", "siswa", &s.id, &n.mapel_nama).await;
    detail_redirect(&s.id, "Nilai dihapus")
}
