use super::{
    err_response, flash_of, html_response, non_empty, parse_opt_i64, redirect_to, semester_of_month,
    ta_aktif, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{hari_nama, Jadwal};
use crate::views::{shell_for, JadwalTemplate, JadwalView, PenggantiView};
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
    user.is_tu() || user.is_wakasis() || user.is_operator()
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let (ta_id, ta_nama) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester = params
        .get("semester")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| semester_of_month(crate::handlers::guru::bulan_ini()).to_string());
    let f_rombel = params.get("rombel_id").cloned().unwrap_or_default();
    let f_guru = params.get("guru_id").cloned().unwrap_or_default();

    let mut binds: Vec<BV> = vec![
        BV::S(user.sekolah_id.clone()),
        BV::S(ta_id.clone()),
        BV::S(semester.clone()),
    ];
    let mut conds: Vec<String> = vec![
        "j.sekolah_id = $1".to_string(),
        "j.tahun_ajaran_id = $2".to_string(),
        "j.semester = $3".to_string(),
    ];
    if !f_rombel.is_empty() {
        binds.push(BV::S(f_rombel.clone()));
        conds.push(format!("j.rombel_id = ${}", binds.len()));
    }
    if !f_guru.is_empty() {
        binds.push(BV::S(f_guru.clone()));
        conds.push(format!("j.guru_id = ${}", binds.len()));
    }
    let sql = format!(
        "SELECT j.*, m.nama AS mapel_nama, r.nama AS rombel_nama, g.nama AS guru_nama \
         FROM jadwal_pelajaran j \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru g ON g.id = j.guru_id \
         WHERE {} ORDER BY j.hari, j.jp_mulai, r.nama",
        conds.join(" AND ")
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let items: Vec<JadwalView> = rows
        .iter()
        .map(|r| {
            let j = Jadwal::from_row(r);
            JadwalView {
                id: j.id.clone(),
                hari_label: hari_nama(j.hari),
                jp_label: format!("JP {}-{}", j.jp_mulai, j.jp_selesai),
                mapel_nama: j.mapel_nama.clone(),
                rombel_nama: j.rombel_nama.clone(),
                guru_nama: j.guru_nama.clone(),
                ruang: j.ruang.clone(),
            }
        })
        .collect();

    let lrows = sqlx::query(&st.db.q(
        "SELECT l.*, m.nama AS mapel_nama, r.nama AS rombel_nama, \
         ga.nama AS guru_asli_nama, gp.nama AS guru_pengganti_nama \
         FROM guru_pengganti_log l \
         JOIN jadwal_pelajaran j ON j.id = l.jadwal_id \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru ga ON ga.id = l.guru_asli_id \
         LEFT JOIN guru gp ON gp.id = l.guru_pengganti_id \
         WHERE l.sekolah_id = $1 ORDER BY l.tanggal DESC, l.created_at DESC LIMIT 20",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let logs: Vec<PenggantiView> = lrows
        .iter()
        .map(|r| PenggantiView {
            tanggal: crate::db::col_s(r, "tanggal"),
            mapel_nama: crate::db::col_so(r, "mapel_nama").unwrap_or_default(),
            rombel_nama: crate::db::col_so(r, "rombel_nama").unwrap_or_default(),
            guru_asli: crate::db::col_so(r, "guru_asli_nama").unwrap_or_default(),
            guru_pengganti: crate::db::col_so(r, "guru_pengganti_nama").unwrap_or_default(),
            keterangan: crate::db::col_s(r, "keterangan"),
        })
        .collect();

    html_response(JadwalTemplate {
        shell: shell_for(&st.db, &user, "Jadwal Pelajaran", flash_of(&params)).await,
        rows: items,
        logs,
        rombel_options: crate::handlers::guru::rombel_options(&st, &user.sekolah_id).await,
        guru_options: crate::handlers::guru::guru_options(&st, &user.sekolah_id).await,
        mapel_options: crate::handlers::guru::mapel_options(&st, &user.sekolah_id).await,
        can_manage: can_manage(&user),
        ta_nama,
        semester,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JadwalForm {
    pub semester: String,
    pub rombel_id: String,
    pub hari: String,
    pub jp_mulai: String,
    pub jp_selesai: String,
    pub mapel_id: String,
    pub guru_id: String,
    pub ruang: String,
    pub keterangan: String,
}

pub async fn add(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<JadwalForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let (ta_id, _) = match ta_aktif(&st.db, &user.sekolah_id).await {
        Some(v) => v,
        None => return redirect_to("/jadwal?msg=Tidak+ada+tahun+ajaran+aktif"),
    };
    let semester = non_empty(&f.semester).unwrap_or_else(|| {
        semester_of_month(crate::handlers::guru::bulan_ini()).to_string()
    });
    let hari = parse_opt_i64(&f.hari).unwrap_or(0);
    let jp_mulai = parse_opt_i64(&f.jp_mulai).unwrap_or(0);
    let jp_selesai = parse_opt_i64(&f.jp_selesai).unwrap_or(0);
    if f.rombel_id.trim().is_empty()
        || f.mapel_id.trim().is_empty()
        || f.guru_id.trim().is_empty()
        || !(1..=6).contains(&hari)
        || jp_mulai < 1
        || jp_selesai < jp_mulai
        || jp_selesai > 12
    {
        return redirect_to("/jadwal?msg=Isian+jadwal+tidak+valid");
    }
    // Deteksi konflik guru / rombel / ruang pada hari & rentang JP yang sama.
    let crows = sqlx::query(&st.db.q(
        "SELECT * FROM jadwal_pelajaran WHERE sekolah_id = $1 AND tahun_ajaran_id = $2 AND semester = $3 AND hari = $4",
    ))
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(hari)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    for r in &crows {
        let j = Jadwal::from_row(r);
        let overlap = j.jp_mulai <= jp_selesai && j.jp_selesai >= jp_mulai;
        if !overlap {
            continue;
        }
        let same_guru = crate::db::col_s(r, "guru_id") == f.guru_id.trim();
        let same_rombel = crate::db::col_s(r, "rombel_id") == f.rombel_id.trim();
        let ruang_new = f.ruang.trim();
        let same_ruang = !ruang_new.is_empty()
            && crate::db::col_s(r, "ruang").eq_ignore_ascii_case(ruang_new);
        if same_guru || same_rombel || same_ruang {
            let jenis = if same_guru {
                "guru"
            } else if same_rombel {
                "rombel"
            } else {
                "ruang"
            };
            return redirect_to(&format!(
                "/jadwal?msg=Konflik+jadwal:+{}+sudah+terpakai+pada+JP+{}-{}+hari+ini",
                jenis, j.jp_mulai, j.jp_selesai
            ));
        }
    }
    let res = sqlx::query(&st.db.q(
        "INSERT INTO jadwal_pelajaran (id, sekolah_id, tahun_ajaran_id, semester, rombel_id, hari, jp_mulai, jp_selesai, mapel_id, guru_id, ruang, keterangan, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&semester)
    .bind(f.rombel_id.trim())
    .bind(hari)
    .bind(jp_mulai)
    .bind(jp_selesai)
    .bind(f.mapel_id.trim())
    .bind(f.guru_id.trim())
    .bind(non_empty(&f.ruang))
    .bind(non_empty(&f.keterangan))
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    if res.is_err() {
        return redirect_to("/jadwal?msg=Gagal+menyimpan+jadwal+(cek+pilihan+guru/mapel/rombel)");
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_jadwal", "jadwal", "", &format!("{} JP {}-{}", hari_nama(hari), jp_mulai, jp_selesai)).await;
    redirect_to("/jadwal?msg=Jadwal+ditambahkan")
}

pub async fn delete(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM guru_pengganti_log WHERE jadwal_id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    let _ = sqlx::query(&st.db.q(
        "DELETE FROM jadwal_pelajaran WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_jadwal", "jadwal", &id, "Menghapus jadwal pelajaran").await;
    redirect_to("/jadwal?msg=Jadwal+dihapus")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PenggantiForm {
    pub tanggal: String,
    pub guru_pengganti_id: String,
    pub keterangan: String,
}

pub async fn add_pengganti(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PenggantiForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT guru_id FROM jadwal_pelajaran WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let guru_asli = match rows.into_iter().next() {
        Some(r) => crate::db::col_s(&r, "guru_id"),
        None => return err_response(StatusCode::NOT_FOUND, "Jadwal tidak ditemukan."),
    };
    if f.guru_pengganti_id.trim().is_empty() {
        return redirect_to("/jadwal?msg=Pilih+guru+pengganti");
    }
    let tanggal = non_empty(&f.tanggal).unwrap_or_else(crate::db::today_str);
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO guru_pengganti_log (id, sekolah_id, jadwal_id, tanggal, guru_asli_id, guru_pengganti_id, keterangan, oleh_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&id)
    .bind(&tanggal)
    .bind(&guru_asli)
    .bind(f.guru_pengganti_id.trim())
    .bind(non_empty(&f.keterangan))
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "guru_pengganti", "jadwal", &id, &format!("Pengganti pada {}", tanggal)).await;
    redirect_to("/jadwal?msg=Guru+pengganti+dicatat")
}
