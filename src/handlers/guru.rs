use super::{
    err_response, flash_of, html_response, load_sekolah, non_empty, parse_opt_i64, redirect_to,
    semester_of_month, ta_aktif,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{Guru, Jadwal, Penugasan, PeranGuru, hari_nama};
use crate::views::{
    shell_for, BebanItem, GuruDetailTemplate, GuruItem, GuruListTemplate, JadwalItemView, Opt,
    PenugasanView, PeranView, SkGroup, SkTemplate,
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

fn can_manage(user: &AuthUser) -> bool {
    user.is_tu() || user.is_operator()
}

pub fn bulan_ini() -> u32 {
    chrono::Utc::now()
        .format("%m")
        .to_string()
        .parse::<u32>()
        .unwrap_or(7)
}

pub async fn rombel_options(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT r.id AS id, (ta.nama || ' - ' || j.kode || ' ' || r.nama) AS label \
         FROM rombel r JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         JOIN jurusan j ON j.id = r.jurusan_id WHERE r.sekolah_id = $1 \
         ORDER BY ta.aktif DESC, r.tingkat, j.kode, r.nama",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "label"),
        })
        .collect()
}

pub async fn ta_options(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM tahun_ajaran WHERE sekolah_id = $1 ORDER BY nama DESC",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "nama"),
        })
        .collect()
}

pub async fn mapel_options(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM mapel WHERE sekolah_id = $1 ORDER BY kelompok, nama",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "nama"),
        })
        .collect()
}

pub async fn guru_options(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM guru WHERE sekolah_id = $1 AND aktif = 1 ORDER BY nama",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "nama"),
        })
        .collect()
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM guru WHERE sekolah_id = $1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<GuruItem> = rows
        .iter()
        .map(|r| {
            let g = Guru::from_row(r);
            GuruItem {
                id: g.id.clone(),
                nama: g.nama.clone(),
                nip: g.nip.clone(),
                nuptk: g.nuptk.clone(),
                status_kepegawaian: g.status_kepegawaian.clone(),
                jabatan: g.jabatan.clone(),
                bidang_keahlian: g.bidang_keahlian.clone(),
                aktif_label: if g.aktif { "Aktif" } else { "Tidak Aktif" }.to_string(),
                aktif_class: if g.aktif { "badge-green" } else { "badge-gray" }.to_string(),
            }
        })
        .collect();
    let urows = sqlx::query(&st.db.q(
        "SELECT id, nama, username FROM users WHERE sekolah_id = $1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let user_options: Vec<Opt> = urows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} ({})",
                crate::db::col_s(r, "nama"),
                crate::db::col_s(r, "username")
            ),
        })
        .collect();
    html_response(GuruListTemplate {
        shell: shell_for(&st.db, &user, "Data Guru (GTK)", flash_of(&params)).await,
        rows: items,
        user_options,
        can_manage: can_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GuruForm {
    pub user_id: String,
    pub nama: String,
    pub nip: String,
    pub nuptk: String,
    pub jenis_kelamin: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub email: String,
    pub status_kepegawaian: String,
    pub jabatan: String,
    pub bidang_keahlian: String,
    pub sertifikat_no: String,
    pub sertifikat_mapel: String,
    pub aktif: String,
}

pub async fn create(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<GuruForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return redirect_to("/guru?msg=Nama+guru+wajib+diisi");
    }
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO guru (id, sekolah_id, user_id, nama, nip, nuptk, jenis_kelamin, agama, alamat, telepon, email, status_kepegawaian, jabatan, bidang_keahlian, sertifikat_no, sertifikat_mapel, aktif, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(non_empty(&f.user_id))
    .bind(f.nama.trim())
    .bind(non_empty(&f.nip))
    .bind(non_empty(&f.nuptk))
    .bind(non_empty(&f.jenis_kelamin))
    .bind(non_empty(&f.agama))
    .bind(non_empty(&f.alamat))
    .bind(non_empty(&f.telepon))
    .bind(non_empty(&f.email))
    .bind(non_empty(&f.status_kepegawaian))
    .bind(non_empty(&f.jabatan))
    .bind(non_empty(&f.bidang_keahlian))
    .bind(non_empty(&f.sertifikat_no))
    .bind(non_empty(&f.sertifikat_mapel))
    .bind(if f.aktif.trim() == "0" { 0 } else { 1 })
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_guru", "guru", &id, f.nama.trim()).await;
    redirect_to(&format!("/guru/{}?msg=Data+guru+ditambahkan", id))
}

async fn load_guru(st: &AppState, sekolah_id: &str, id: &str) -> Option<Guru> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM guru WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(id)
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| Guru::from_row(&r))
}

pub async fn detail(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let g = match load_guru(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Data guru tidak ditemukan."),
    };
    let prows = sqlx::query(&st.db.q(
        "SELECT p.id AS id, ta.nama AS tahun_ajaran_nama, p.semester AS semester, \
         m.nama AS mapel_nama, r.nama AS rombel_nama, p.jp_per_minggu AS jp_per_minggu, \
         p.sk_nomor AS sk_nomor, p.keterangan AS keterangan \
         FROM penugasan_mengajar p \
         LEFT JOIN tahun_ajaran ta ON ta.id = p.tahun_ajaran_id \
         LEFT JOIN mapel m ON m.id = p.mapel_id \
         LEFT JOIN rombel r ON r.id = p.rombel_id \
         WHERE p.guru_id = $1 ORDER BY ta.aktif DESC, ta.nama DESC, p.semester, r.nama",
    ))
    .bind(&g.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let penugasan_raw: Vec<Penugasan> = prows.iter().map(Penugasan::from_row).collect();
    let penugasan: Vec<PenugasanView> = penugasan_raw
        .iter()
        .map(|p| PenugasanView {
            id: p.id.clone(),
            ta_nama: p.tahun_ajaran_nama.clone(),
            semester: p.semester.clone(),
            mapel_nama: p.mapel_nama.clone(),
            rombel_nama: p.rombel_nama.clone(),
            jp: p.jp_per_minggu,
            sk_nomor: p.sk_nomor.clone(),
        })
        .collect();
    // Beban per TA+semester
    let mut beban_map: Vec<BebanItem> = Vec::new();
    for p in &penugasan {
        let label = format!("{} - Sem. {}", p.ta_nama, p.semester);
        if let Some(b) = beban_map.iter_mut().find(|b| b.label == label) {
            b.jp += p.jp;
            b.jumlah_rombel += 1;
        } else {
            beban_map.push(BebanItem {
                label,
                jp: p.jp,
                jumlah_rombel: 1,
                melebihi_batas: false,
            });
        }
    }
    for b in beban_map.iter_mut() {
        b.melebihi_batas = b.jp > 40;
    }

    let perows = sqlx::query(&st.db.q(
        "SELECT pg.*, ta.nama AS tahun_ajaran_nama, r.nama AS rombel_nama \
         FROM peran_guru pg LEFT JOIN tahun_ajaran ta ON ta.id = pg.tahun_ajaran_id \
         LEFT JOIN rombel r ON r.id = pg.rombel_id \
         WHERE pg.guru_id = $1 ORDER BY ta.nama DESC, pg.semester",
    ))
    .bind(&g.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let peran: Vec<PeranView> = perows
        .iter()
        .map(|r| {
            let p = PeranGuru::from_row(r);
            PeranView {
                peran: p.peran.clone(),
                ta_nama: p.tahun_ajaran_nama.clone(),
                semester: p.semester.clone(),
                keterangan: p.keterangan.clone(),
                rombel_nama: p.rombel_nama.clone(),
            }
        })
        .collect();

    let (ta_aktif_id, _) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let semester_ini = semester_of_month(bulan_ini());
    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, m.nama AS mapel_nama, r.nama AS rombel_nama, g.nama AS guru_nama \
         FROM jadwal_pelajaran j \
         LEFT JOIN mapel m ON m.id = j.mapel_id \
         LEFT JOIN rombel r ON r.id = j.rombel_id \
         LEFT JOIN guru g ON g.id = j.guru_id \
         WHERE j.guru_id = $1 AND j.tahun_ajaran_id = $2 AND j.semester = $3 \
         ORDER BY j.hari, j.jp_mulai",
    ))
    .bind(&g.id)
    .bind(&ta_aktif_id)
    .bind(semester_ini)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jadwal_saya: Vec<JadwalItemView> = jrows
        .iter()
        .map(|r| {
            let j = Jadwal::from_row(r);
            JadwalItemView {
                hari_label: hari_nama(j.hari),
                jp_label: format!("JP {}-{}", j.jp_mulai, j.jp_selesai),
                mapel_nama: j.mapel_nama.clone(),
                rombel_nama: j.rombel_nama.clone(),
                guru_nama: j.guru_nama.clone(),
                ruang: j.ruang.clone(),
            }
        })
        .collect();

    html_response(GuruDetailTemplate {
        shell: shell_for(&st.db, &user, &format!("Guru - {}", g.nama), flash_of(&params)).await,
        guru: g,
        penugasan,
        beban: beban_map,
        peran,
        jadwal_saya,
        ta_options: ta_options(&st, &user.sekolah_id).await,
        mapel_options: mapel_options(&st, &user.sekolah_id).await,
        rombel_options: rombel_options(&st, &user.sekolah_id).await,
        can_manage: can_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PenugasanForm {
    pub tahun_ajaran_id: String,
    pub semester: String,
    pub mapel_id: String,
    pub rombel_id: String,
    pub jp_per_minggu: String,
    pub sk_nomor: String,
    pub keterangan: String,
}

pub async fn add_penugasan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PenugasanForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let g = match load_guru(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Data guru tidak ditemukan."),
    };
    if f.mapel_id.trim().is_empty() || f.rombel_id.trim().is_empty() || f.tahun_ajaran_id.trim().is_empty() {
        return redirect_to(&format!("/guru/{}?msg=Lengkapi+tahun+ajaran,+mapel,+dan+rombel", g.id));
    }
    let jp = parse_opt_i64(&f.jp_per_minggu).unwrap_or(0);
    let res = sqlx::query(&st.db.q(
        "INSERT INTO penugasan_mengajar (id, sekolah_id, tahun_ajaran_id, semester, guru_id, mapel_id, rombel_id, jp_per_minggu, sk_nomor, keterangan, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(f.tahun_ajaran_id.trim())
    .bind(non_empty(&f.semester).unwrap_or_else(|| "Ganjil".to_string()))
    .bind(&g.id)
    .bind(f.mapel_id.trim())
    .bind(f.rombel_id.trim())
    .bind(jp)
    .bind(non_empty(&f.sk_nomor))
    .bind(non_empty(&f.keterangan))
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    if res.is_err() {
        return redirect_to(&format!("/guru/{}?msg=Gagal+menyimpan+penugasan+(cek+pilihan)", g.id));
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_penugasan", "guru", &g.id, &format!("jp={}", jp)).await;
    redirect_to(&format!("/guru/{}?msg=Penugasan+mengajar+ditambahkan", g.id))
}

pub async fn delete_penugasan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q("SELECT guru_id FROM penugasan_mengajar WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let gid = rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "guru_id"))
        .unwrap_or_default();
    let _ = sqlx::query(&st.db.q("DELETE FROM penugasan_mengajar WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_penugasan", "guru", &gid, "Menghapus penugasan mengajar").await;
    redirect_to(&format!("/guru/{}?msg=Penugasan+dihapus", gid))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PeranForm {
    pub tahun_ajaran_id: String,
    pub semester: String,
    pub peran: String,
    pub rombel_id: String,
    pub keterangan: String,
}

pub async fn add_peran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PeranForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let g = match load_guru(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Data guru tidak ditemukan."),
    };
    if f.peran.trim().is_empty() {
        return redirect_to(&format!("/guru/{}?msg=Peran+wajib+diisi", g.id));
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO peran_guru (id, sekolah_id, tahun_ajaran_id, semester, guru_id, peran, rombel_id, keterangan, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(non_empty(&f.tahun_ajaran_id))
    .bind(non_empty(&f.semester))
    .bind(&g.id)
    .bind(f.peran.trim())
    .bind(non_empty(&f.rombel_id))
    .bind(non_empty(&f.keterangan))
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_peran_guru", "guru", &g.id, f.peran.trim()).await;
    redirect_to(&format!("/guru/{}?msg=Peran+guru+ditambahkan", g.id))
}

pub async fn delete_peran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q("SELECT guru_id FROM peran_guru WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let gid = rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "guru_id"))
        .unwrap_or_default();
    let _ = sqlx::query(&st.db.q("DELETE FROM peran_guru WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    redirect_to(&format!("/guru/{}?msg=Peran+dihapus", gid))
}

// ---------- Cetak SK pembagian tugas mengajar ----------

pub async fn sk_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_operator() || user.is_kepsek()) {
        return forbidden();
    }
    let (ta_aktif_id, ta_aktif_nama) = ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
    let ta_id = params.get("ta").cloned().filter(|s| !s.is_empty()).unwrap_or(ta_aktif_id);
    let semester = params
        .get("semester")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| semester_of_month(bulan_ini()).to_string());
    let tarows = sqlx::query(&st.db.q(
        "SELECT nama FROM tahun_ajaran WHERE id = $1",
    ))
    .bind(&ta_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let ta_nama = tarows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "nama"))
        .unwrap_or(ta_aktif_nama);
    let prows = sqlx::query(&st.db.q(
        "SELECT p.id AS id, ta.nama AS tahun_ajaran_nama, p.semester AS semester, \
         m.nama AS mapel_nama, r.nama AS rombel_nama, p.jp_per_minggu AS jp_per_minggu, \
         p.sk_nomor AS sk_nomor, p.keterangan AS keterangan, g.nama AS guru_nama \
         FROM penugasan_mengajar p \
         LEFT JOIN tahun_ajaran ta ON ta.id = p.tahun_ajaran_id \
         LEFT JOIN mapel m ON m.id = p.mapel_id \
         LEFT JOIN rombel r ON r.id = p.rombel_id \
         JOIN guru g ON g.id = p.guru_id \
         WHERE p.sekolah_id = $1 AND p.tahun_ajaran_id = $2 AND p.semester = $3 \
         ORDER BY g.nama, m.nama, r.nama",
    ))
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&semester)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut groups: Vec<SkGroup> = Vec::new();
    for r in &prows {
        let gname = crate::db::col_so(r, "guru_nama").unwrap_or_default();
        let p = Penugasan::from_row(r);
        let item = PenugasanView {
            id: p.id.clone(),
            ta_nama: p.tahun_ajaran_nama.clone(),
            semester: p.semester.clone(),
            mapel_nama: p.mapel_nama.clone(),
            rombel_nama: p.rombel_nama.clone(),
            jp: p.jp_per_minggu,
            sk_nomor: p.sk_nomor.clone(),
        };
        if let Some(gr) = groups.iter_mut().find(|x| x.guru_nama == gname) {
            gr.items.push(item);
        } else {
            groups.push(SkGroup {
                guru_nama: gname,
                items: vec![item],
            });
        }
    }
    html_response(SkTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        groups,
        ta_nama,
        semester,
        tanggal_cetak: crate::db::today_str(),
    })
}
