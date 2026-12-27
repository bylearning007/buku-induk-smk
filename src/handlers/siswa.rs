use super::{
    can_catatan, can_dokumen, can_kelulusan, can_mutasi, can_view_siswa, catatan_bk_of,
    catatan_wali_of, detail_view, dokumen_of, err_response, flash_of, html_response, kelulusan_of,
    load_sekolah, load_siswa, BindAll, mutasi_of, non_empty, orang_tua_of, orang_tua_views,
    parse_opt_i64, pelanggaran_of, pkl_of, prestasi_of, pendidikan_of, redirect_to, riwayat_of,
    today_year, ukk_of, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{Jurusan, Rombel, Siswa, SISWA_SELECT};
use crate::views::{
    status_class, CetakTemplate, FormValues, Opt, Shell, shell_for, SiswaDetailTemplate, SiswaEditTemplate,
    SiswaFormTemplate, SiswaItem, SiswaListTemplate,
};
use crate::AppState;
use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

const MAX_UPLOAD: usize = 5 * 1024 * 1024;
const PER_PAGE: i64 = 20;

fn detail_redirect(id: &str, msg: &str) -> Response {
    redirect_to(&format!("/siswa/{}?msg={}", id, msg.replace(' ', "+")))
}

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn not_found_siswa() -> Response {
    err_response(StatusCode::NOT_FOUND, "Data siswa tidak ditemukan.")
}

async fn jurusan_list(st: &AppState, sekolah_id: &str) -> Vec<Jurusan> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Jurusan::from_row).collect()
}

async fn rombel_opts(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT r.id AS id, (ta.nama || ' - ' || j.kode || ' ' || r.nama) AS label \
         FROM rombel r \
         JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         JOIN jurusan j ON j.id = r.jurusan_id \
         WHERE r.sekolah_id = $1 ORDER BY r.tingkat, j.kode, r.nama",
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

// ---------- Daftar siswa ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ListQuery {
    pub q: Option<String>,
    pub jurusan: Option<String>,
    pub tingkat: Option<String>,
    pub status: Option<String>,
    pub tahun: Option<String>,
    pub page: Option<String>,
    pub msg: Option<String>,
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let q = params.get("q").cloned().unwrap_or_default();
    let f_jurusan = params.get("jurusan").cloned().unwrap_or_default();
    let f_tingkat = params.get("tingkat").cloned().unwrap_or_default();
    let f_status = params.get("status").cloned().unwrap_or_default();
    let f_tahun = params.get("tahun").cloned().unwrap_or_default();
    let page: i64 = params
        .get("page")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);

    let mut binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone())];
    let mut conds: Vec<String> = vec!["s.sekolah_id = $1".to_string()];

    if let Some(rombel) = user.scoped_rombel() {
        binds.push(BV::S(rombel));
        conds.push(format!("s.rombel_id = ${}", binds.len()));
    }
    if !q.trim().is_empty() {
        let like = format!("%{}%", q.trim().to_lowercase());
        let mut parts: Vec<String> = Vec::new();
        for col in ["s.nama", "s.nisn", "s.nomor_induk", "s.nis"] {
            binds.push(BV::S(like.clone()));
            parts.push(format!("LOWER({}) LIKE ${}", col, binds.len()));
        }
        conds.push(format!("({})", parts.join(" OR ")));
    }
    if !f_jurusan.is_empty() {
        binds.push(BV::S(f_jurusan.clone()));
        conds.push(format!("s.jurusan_id = ${}", binds.len()));
    }
    if let Some(t) = parse_opt_i64(&f_tingkat) {
        binds.push(BV::I(t));
        conds.push(format!("s.tingkat = ${}", binds.len()));
    }
    if !f_status.is_empty() {
        binds.push(BV::S(f_status.clone()));
        conds.push(format!("s.status = ${}", binds.len()));
    }
    if let Some(t) = parse_opt_i64(&f_tahun) {
        binds.push(BV::I(t));
        conds.push(format!("s.tahun_masuk = ${}", binds.len()));
    }
    let where_clause = conds.join(" AND ");

    let count_sql = format!("SELECT COUNT(*) AS c FROM siswa s WHERE {}", where_clause);
    let count_rows = sqlx::query(&st.db.q(&count_sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let total_data = count_rows
        .into_iter()
        .next()
        .map(|r| col_i(&r, "c"))
        .unwrap_or(0);
    let total_pages = ((total_data + PER_PAGE - 1) / PER_PAGE).max(1);
    let page = page.min(total_pages);
    let offset = (page - 1) * PER_PAGE;

    let data_sql = format!(
        "{} WHERE {} ORDER BY s.tahun_masuk DESC, s.tingkat ASC, s.nama ASC LIMIT {} OFFSET {}",
        SISWA_SELECT, where_clause, PER_PAGE, offset
    );
    let rows = sqlx::query(&st.db.q(&data_sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let students: Vec<SiswaItem> = rows
        .iter()
        .map(|r| {
            let s = Siswa::from_row(r);
            SiswaItem {
                id: s.id.clone(),
                nomor_induk: s.nomor_induk.clone(),
                nisn: s.nisn.clone(),
                nama: s.nama.clone(),
                jurusan_nama: s.jurusan_nama.clone(),
                tingkat_label: s.tingkat_label(),
                rombel_nama: s.rombel_nama.clone(),
                status: s.status.clone(),
                status_class: status_class(&s.status),
                tahun_masuk: s.tahun_masuk,
            }
        })
        .collect();

    let trows = sqlx::query(&st.db.q(
        "SELECT DISTINCT tahun_masuk FROM siswa WHERE sekolah_id = $1 ORDER BY tahun_masuk DESC",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let tahun_list: Vec<crate::views::TahunOpt> = trows
        .iter()
        .map(|r| {
            let v = col_i(r, "tahun_masuk").to_string();
            crate::views::TahunOpt {
                selected: v == f_tahun,
                label: v.clone(),
                value: v,
            }
        })
        .collect();

    let jurusan_opts: Vec<crate::views::JurusanOpt> = jurusan_list(&st, &user.sekolah_id)
        .await
        .iter()
        .map(|j| crate::views::JurusanOpt {
            id: j.id.clone(),
            label: format!("{} - {}", j.kode, j.nama),
            selected: j.id == f_jurusan,
        })
        .collect();

    html_response(SiswaListTemplate {
        shell: shell_for(&st.db, &user, "Buku Induk Siswa", flash_of(&params)).await,
        students,
        q,
        f_jurusan,
        f_tingkat,
        f_status,
        f_tahun,
        page,
        total_pages,
        total_data,
        jurusan_list: jurusan_opts,
        tahun_list,
        can_create: user.is_tu(),
    })
}

// ---------- Formulir tambah siswa ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CreateForm {
    pub nomor_induk: String,
    pub nis: String,
    pub nisn: String,
    pub nama: String,
    pub tempat_lahir: String,
    pub tanggal_lahir: String,
    pub jenis_kelamin: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub email: String,
    pub gol_darah: String,
    pub tinggi_badan: String,
    pub berat_badan: String,
    pub bahasa_rumah: String,
    pub anak_ke: String,
    pub jumlah_saudara: String,
    pub keterangan_kesehatan: String,
    pub status_awal: String,
    pub tanggal_masuk: String,
    pub tahun_masuk: String,
    pub rombel_id: String,
    pub jenjang_asal: String,
    pub asal_sekolah: String,
    pub asal_alamat: String,
    pub tahun_lulus_asal: String,
    pub ijazah_asal_nomor: String,
    pub ayah_nama: String,
    pub ayah_nik: String,
    pub ayah_pendidikan: String,
    pub ayah_pekerjaan: String,
    pub ayah_penghasilan: String,
    pub ayah_agama: String,
    pub ayah_alamat: String,
    pub ayah_telepon: String,
    pub ibu_nama: String,
    pub ibu_nik: String,
    pub ibu_pendidikan: String,
    pub ibu_pekerjaan: String,
    pub ibu_penghasilan: String,
    pub ibu_agama: String,
    pub ibu_alamat: String,
    pub ibu_telepon: String,
    pub wali_nama: String,
    pub wali_nik: String,
    pub wali_pendidikan: String,
    pub wali_pekerjaan: String,
    pub wali_penghasilan: String,
    pub wali_agama: String,
    pub wali_alamat: String,
    pub wali_telepon: String,
    pub wali_keterangan: String,
}

fn form_values(f: &CreateForm) -> FormValues {
    FormValues {
        nomor_induk: f.nomor_induk.clone(),
        nis: f.nis.clone(),
        nisn: f.nisn.clone(),
        nama: f.nama.clone(),
        tempat_lahir: f.tempat_lahir.clone(),
        tanggal_lahir: f.tanggal_lahir.clone(),
        jenis_kelamin: f.jenis_kelamin.clone(),
        agama: f.agama.clone(),
        alamat: f.alamat.clone(),
        telepon: f.telepon.clone(),
        email: f.email.clone(),
        gol_darah: f.gol_darah.clone(),
        bahasa_rumah: f.bahasa_rumah.clone(),
        keterangan_kesehatan: f.keterangan_kesehatan.clone(),
    }
}

async fn render_create_form(
    st: &AppState,
    user: &AuthUser,
    error: Option<String>,
    v: FormValues,
) -> Response {
    html_response(SiswaFormTemplate {
        shell: shell_for(&st.db, user, "Tambah Siswa Baru", None).await,
        jurusan_list: jurusan_list(st, &user.sekolah_id).await,
        rombel_list: rombel_opts(st, &user.sekolah_id).await,
        tahun_default: today_year().to_string(),
        error,
        v,
    })
}

pub async fn form_create(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    render_create_form(&st, &user, None, FormValues::default()).await
}

pub async fn generate_nomor_induk(st: &AppState, sekolah_id: &str, jurusan_id: &str, tahun: i64) -> String {
    let kode_rows = sqlx::query(&st.db.q("SELECT kode FROM jurusan WHERE id = $1"))
        .bind(jurusan_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let kode = kode_rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "kode"))
        .unwrap_or_else(|| "UMUM".to_string());
    let count_rows = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND jurusan_id = $2 AND tahun_masuk = $3",
    ))
    .bind(sekolah_id)
    .bind(jurusan_id)
    .bind(tahun)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut seq = count_rows
        .into_iter()
        .next()
        .map(|r| col_i(&r, "c"))
        .unwrap_or(0)
        + 1;
    loop {
        let candidate = format!("{}/{}/{:03}", tahun, kode, seq);
        let exists = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nomor_induk = $2",
        ))
        .bind(sekolah_id)
        .bind(&candidate)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let n = exists.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
        if n == 0 {
            return candidate;
        }
        seq += 1;
        if seq > 100000 {
            return candidate;
        }
    }
}

struct OrtuaInput {
    hubungan: String,
    nama: String,
    nik: String,
    pendidikan: String,
    pekerjaan: String,
    penghasilan: String,
    agama: String,
    alamat: String,
    telepon: String,
    keterangan: String,
}

async fn insert_orangtua(st: &AppState, siswa_id: &str, o: &OrtuaInput) {
    if o.nama.trim().is_empty() {
        return;
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO orang_tua (id, siswa_id, hubungan, nama, nik, pendidikan, pekerjaan, penghasilan, agama, alamat, telepon, keterangan) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    ))
    .bind(new_id())
    .bind(siswa_id)
    .bind(&o.hubungan)
    .bind(non_empty(&o.nama))
    .bind(non_empty(&o.nik))
    .bind(non_empty(&o.pendidikan))
    .bind(non_empty(&o.pekerjaan))
    .bind(non_empty(&o.penghasilan))
    .bind(non_empty(&o.agama))
    .bind(non_empty(&o.alamat))
    .bind(non_empty(&o.telepon))
    .bind(non_empty(&o.keterangan))
    .execute(&st.db.pool)
    .await;
}

pub async fn create(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<CreateForm>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let v = form_values(&f);
    if f.nama.trim().is_empty() {
        return render_create_form(&st, &user, Some("Nama siswa wajib diisi.".into()), v).await;
    }
    let nisn = f.nisn.trim().to_string();
    if !nisn.is_empty() && !crate::models::valid_nisn(&nisn) {
        return render_create_form(
            &st,
            &user,
            Some("NISN harus tepat 10 digit angka.".into()),
            v,
        )
        .await;
    }
    if !crate::models::valid_tanggal(f.tanggal_lahir.trim())
        || !crate::models::valid_tanggal(f.tanggal_masuk.trim())
    {
        return render_create_form(
            &st,
            &user,
            Some("Format tanggal harus YYYY-MM-DD.".into()),
            v,
        )
        .await;
    }
    // Rombel terpilih menentukan jurusan, tingkat, tahun ajaran, dan wali.
    let rrows = sqlx::query(&st.db.q(
        "SELECT * FROM rombel WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(f.rombel_id.trim())
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let rombel = match rrows.into_iter().next() {
        Some(r) => r,
        None => {
            return render_create_form(
                &st,
                &user,
                Some("Rombel/kelas wajib dipilih dari daftar yang tersedia.".into()),
                v,
            )
            .await
        }
    };
    let jurusan_id = crate::db::col_s(&rombel, "jurusan_id");
    let tingkat = col_i(&rombel, "tingkat");
    let tahun_ajaran_id = crate::db::col_s(&rombel, "tahun_ajaran_id");
    let wali_nama = crate::db::col_s(&rombel, "wali_nama");

    let tahun_masuk = parse_opt_i64(&f.tahun_masuk).unwrap_or_else(today_year);
    let nomor_induk = if f.nomor_induk.trim().is_empty() {
        generate_nomor_induk(&st, &user.sekolah_id, &jurusan_id, tahun_masuk).await
    } else {
        f.nomor_induk.trim().to_string()
    };
    // Cek duplikat nomor induk & NISN (query terpisah agar portabel SQLite/PostgreSQL)
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nomor_induk = $2",
    ))
    .bind(&user.sekolah_id)
    .bind(&nomor_induk)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let dup_n = dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    let mut nisn_dup = 0i64;
    if !nisn.is_empty() {
        let r2 = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nisn = $2",
        ))
        .bind(&user.sekolah_id)
        .bind(&nisn)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        nisn_dup = r2.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    }
    if dup_n > 0 || nisn_dup > 0 {
        return render_create_form(
            &st,
            &user,
            Some("Nomor Induk atau NISN sudah digunakan siswa lain.".into()),
            v,
        )
        .await;
    }

    let siswa_id = new_id();
    let now = now_str();
    let status_awal = if f.status_awal.trim().is_empty() {
        "Baru".to_string()
    } else {
        f.status_awal.trim().to_string()
    };
    let jenis_kelamin = if f.jenis_kelamin.trim().is_empty() {
        "L".to_string()
    } else {
        f.jenis_kelamin.trim().to_string()
    };
    let tanggal_masuk = {
        let t = f.tanggal_masuk.trim().to_string();
        if t.is_empty() {
            crate::db::today_str()
        } else {
            t
        }
    };
    let binds: Vec<BV> = vec![
        BV::S(siswa_id.clone()),
        BV::S(user.sekolah_id.clone()),
        BV::S(nomor_induk.clone()),
        BV::O(non_empty(&f.nis)),
        BV::O(if nisn.is_empty() { None } else { Some(nisn.clone()) }),
        BV::S(f.nama.trim().to_string()),
        BV::O(non_empty(&f.tempat_lahir)),
        BV::O(non_empty(&f.tanggal_lahir)),
        BV::S(jenis_kelamin.clone()),
        BV::O(non_empty(&f.agama)),
        BV::O(non_empty(&f.alamat)),
        BV::O(non_empty(&f.telepon)),
        BV::O(non_empty(&f.email)),
        BV::O(non_empty(&f.gol_darah)),
        BV::N(parse_opt_i64(&f.tinggi_badan)),
        BV::N(parse_opt_i64(&f.berat_badan)),
        BV::O(non_empty(&f.keterangan_kesehatan)),
        BV::O(non_empty(&f.bahasa_rumah)),
        BV::N(parse_opt_i64(&f.anak_ke)),
        BV::N(parse_opt_i64(&f.jumlah_saudara)),
        BV::S(status_awal.clone()),
        BV::S(tanggal_masuk.clone()),
        BV::I(tahun_masuk),
        BV::O(non_empty(&f.asal_sekolah)),
        BV::O(non_empty(&f.asal_alamat)),
        BV::N(parse_opt_i64(&f.tahun_lulus_asal)),
        BV::O(non_empty(&f.ijazah_asal_nomor)),
        BV::O(Some(f.rombel_id.trim().to_string())),
        BV::O(Some(jurusan_id.clone())),
        BV::I(tingkat),
        BV::S("Aktif".to_string()),
        BV::S(now.clone()),
        BV::S(now.clone()),
    ];
    let res = sqlx::query(&st.db.q(
        "INSERT INTO siswa (id, sekolah_id, nomor_induk, nis, nisn, nama, tempat_lahir, tanggal_lahir, jenis_kelamin, agama, alamat, telepon, email, gol_darah, tinggi_badan, berat_badan, keterangan_kesehatan, bahasa_rumah, anak_ke, jumlah_saudara, status_awal, tanggal_masuk, tahun_masuk, asal_sekolah, asal_alamat, tahun_lulus_asal, ijazah_asal_nomor, rombel_id, jurusan_id, tingkat, status, created_at, updated_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29,$30,$31,$32,$33)",
    ))
    .with_args(&binds)
    .execute(&st.db.pool)
    .await;
    if let Err(e) = res {
        eprintln!("Gagal insert siswa: {:?}", e);
        return render_create_form(
            &st,
            &user,
            Some("Gagal menyimpan siswa. Periksa kembali isian (kemungkinan data duplikat).".into()),
            v,
        )
        .await;
    }

    insert_orangtua(
        &st,
        &siswa_id,
        &OrtuaInput {
            hubungan: "Ayah".into(),
            nama: f.ayah_nama.clone(),
            nik: f.ayah_nik.clone(),
            pendidikan: f.ayah_pendidikan.clone(),
            pekerjaan: f.ayah_pekerjaan.clone(),
            penghasilan: f.ayah_penghasilan.clone(),
            agama: f.ayah_agama.clone(),
            alamat: f.ayah_alamat.clone(),
            telepon: f.ayah_telepon.clone(),
            keterangan: String::new(),
        },
    )
    .await;
    insert_orangtua(
        &st,
        &siswa_id,
        &OrtuaInput {
            hubungan: "Ibu".into(),
            nama: f.ibu_nama.clone(),
            nik: f.ibu_nik.clone(),
            pendidikan: f.ibu_pendidikan.clone(),
            pekerjaan: f.ibu_pekerjaan.clone(),
            penghasilan: f.ibu_penghasilan.clone(),
            agama: f.ibu_agama.clone(),
            alamat: f.ibu_alamat.clone(),
            telepon: f.ibu_telepon.clone(),
            keterangan: String::new(),
        },
    )
    .await;
    insert_orangtua(
        &st,
        &siswa_id,
        &OrtuaInput {
            hubungan: "Wali".into(),
            nama: f.wali_nama.clone(),
            nik: f.wali_nik.clone(),
            pendidikan: f.wali_pendidikan.clone(),
            pekerjaan: f.wali_pekerjaan.clone(),
            penghasilan: f.wali_penghasilan.clone(),
            agama: f.wali_agama.clone(),
            alamat: f.wali_alamat.clone(),
            telepon: f.wali_telepon.clone(),
            keterangan: f.wali_keterangan.clone(),
        },
    )
    .await;

    if !f.asal_sekolah.trim().is_empty() {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO pendidikan_sebelumnya (id, siswa_id, jenjang, nama_sekolah, alamat, tahun_lulus, nomor_ijazah) VALUES ($1,$2,$3,$4,$5,$6,$7)",
        ))
        .bind(new_id())
        .bind(&siswa_id)
        .bind(non_empty(&f.jenjang_asal).unwrap_or_else(|| "SMP/MTs".to_string()))
        .bind(non_empty(&f.asal_sekolah))
        .bind(non_empty(&f.asal_alamat))
        .bind(parse_opt_i64(&f.tahun_lulus_asal))
        .bind(non_empty(&f.ijazah_asal_nomor))
        .execute(&st.db.pool)
        .await;
    }

    let _ = sqlx::query(&st.db.q(
        "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(new_id())
    .bind(&siswa_id)
    .bind(&user.sekolah_id)
    .bind(&tahun_ajaran_id)
    .bind(f.rombel_id.trim())
    .bind(&jurusan_id)
    .bind(tingkat)
    .bind(&wali_nama)
    .bind("Aktif")
    .bind("Penempatan awal")
    .bind(&tanggal_masuk)
    .bind(Option::<String>::None)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;

    if status_awal == "Pindahan" {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO mutasi (id, siswa_id, jenis, tanggal, sekolah_lawan, alasan, nomor_surat, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        ))
        .bind(new_id())
        .bind(&siswa_id)
        .bind("Masuk")
        .bind(&tanggal_masuk)
        .bind(non_empty(&f.asal_sekolah))
        .bind("Pindahan dari sekolah lain")
        .bind(Option::<String>::None)
        .bind("Mutasi masuk saat penerimaan/pencatatan buku induk")
        .execute(&st.db.pool)
        .await;
    }

    audit(
        &st.db,
        &user.sekolah_id,
        &user.user_id,
        &user.nama,
        "tambah_siswa",
        "siswa",
        &siswa_id,
        &format!("{} ({})", f.nama.trim(), nomor_induk),
    )
    .await;
    super::notify_role(
        &st.db,
        &user.sekolah_id,
        "tu",
        "Siswa baru tercatat",
        &format!(
            "{} ({}) baru masuk buku induk. Lengkapi arsip dokumennya.",
            f.nama.trim(),
            nomor_induk
        ),
    )
    .await;
    detail_redirect(&siswa_id, "Siswa berhasil ditambahkan ke Buku Induk")
}

// ---------- Detail & edit ----------

pub async fn detail(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_view_siswa(&user, &s) {
        return forbidden();
    }
    let prestasi = prestasi_of(&st.db, &s.id).await;
    let pelanggaran = pelanggaran_of(&st.db, &s.id).await;
    let total_poin: i64 = pelanggaran.iter().map(|p| p.poin).sum();

    // Fase 3: nilai, jurnal PKL, opsi industri, rekap rapor.
    let nilai_raw =
        crate::handlers::rapor::nilai_rows_of(&st.db, &user.sekolah_id, &s.id, None, None).await;
    let nilai_rows = crate::handlers::rapor::nilai_views(&st, &user, &s, nilai_raw).await;
    let (nilai_mapel_options, can_input_nilai) = if user.is_tu() {
        (
            crate::handlers::guru::mapel_options(&st, &user.sekolah_id).await,
            true,
        )
    } else {
        let (ta_aktif_id, _) = super::ta_aktif(&st.db, &user.sekolah_id).await.unwrap_or_default();
        let mrows = sqlx::query(&st.db.q(
            "SELECT m.id AS id, m.nama AS nama FROM penugasan_mengajar p \
             JOIN mapel m ON m.id = p.mapel_id \
             JOIN guru g ON g.id = p.guru_id \
             WHERE g.user_id = $1 AND g.aktif = 1 AND p.rombel_id = $2 AND p.tahun_ajaran_id = $3 \
             ORDER BY m.nama",
        ))
        .bind(&user.user_id)
        .bind(&s.rombel_id)
        .bind(&ta_aktif_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let opts: Vec<Opt> = mrows
            .iter()
            .map(|r| Opt {
                id: crate::db::col_s(r, "id"),
                label: crate::db::col_s(r, "nama"),
            })
            .collect();
        let can = !opts.is_empty();
        (opts, can)
    };
    let mut dv = detail_view(&s, &user);
    dv.can_input_nilai = can_input_nilai;

    let jrows = sqlx::query(&st.db.q(
        "SELECT j.*, p.industri AS industri_nama FROM jurnal_pkl j \
         LEFT JOIN pkl p ON p.id = j.pkl_id \
         WHERE j.siswa_id = $1 ORDER BY j.tanggal DESC, j.created_at DESC",
    ))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jurnal_rows: Vec<crate::models::JurnalPkl> =
        jrows.iter().map(crate::models::JurnalPkl::from_row).collect();

    let irows = sqlx::query(&st.db.q(
        "SELECT id, nama FROM industri_pkl WHERE sekolah_id = $1 AND aktif = 1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let industri_options: Vec<Opt> = irows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: crate::db::col_s(r, "nama"),
        })
        .collect();

    let rrows = sqlx::query(&st.db.q(
        "SELECT * FROM rekap_semester WHERE siswa_id = $1 ORDER BY created_at DESC LIMIT 1",
    ))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let rekap_terbaru = rrows.into_iter().next().map(|r| {
        let rec = crate::models::RekapSemester::from_row(&r);
        crate::views::RekapView {
            hadir: rec.hadir,
            izin: rec.izin,
            sakit: rec.sakit,
            alpa: rec.alpa,
            rata_label: crate::models::nilai_label(rec.rata_rata_x100),
            predikat_sikap: rec.predikat_sikap.clone(),
            catatan_wali: rec.catatan_wali.clone(),
        }
    });

    // Fase 5: label akun portal tertaut (bila ada).
    let akun_rows = sqlx::query(&st.db.q(
        "SELECT username, role FROM users WHERE siswa_id = $1 AND sekolah_id = $2 ORDER BY created_at LIMIT 1",
    ))
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let akun_siswa_label = akun_rows
        .into_iter()
        .next()
        .map(|r| {
            format!(
                "{} ({})",
                crate::db::col_s(&r, "username"),
                crate::auth::role_label_of(&crate::db::col_s(&r, "role"))
            )
        })
        .unwrap_or_default();

    // Fase 4: keuangan siswa (nominal hanya untuk peran penuh).
    let keuangan_visible = dv.can_keuangan_full || dv.can_keuangan_flag;
    let mut tagihan_models: Vec<crate::models::Tagihan> = Vec::new();
    if keuangan_visible {
        let tsql = format!(
            "{} WHERE t.sekolah_id = $1 AND t.siswa_id = $2 ORDER BY t.created_at DESC LIMIT 100",
            crate::models::TAGIHAN_SELECT
        );
        let trows = sqlx::query(&st.db.q(&tsql))
            .bind(&user.sekolah_id)
            .bind(&s.id)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
        tagihan_models = trows.iter().map(crate::models::Tagihan::from_row).collect();
    }
    let ada_tunggakan = tagihan_models.iter().any(|t| t.status != "Lunas");
    let tagihan_rows: Vec<crate::views::TagihanView> = if dv.can_keuangan_full {
        tagihan_models
            .iter()
            .map(crate::handlers::keuangan::tagihan_view)
            .collect()
    } else {
        Vec::new()
    };

    html_response(SiswaDetailTemplate {
        shell: shell_for(&st.db, &user, &format!("Buku Induk - {}", s.nama), flash_of(&params)).await,
        siswa: dv,
        orang_tua: orang_tua_views(orang_tua_of(&st.db, &s.id).await, &user),
        pendidikan: pendidikan_of(&st.db, &s.id)
            .await
            .iter()
            .map(crate::views::PendidikanView::from)
            .collect(),
        riwayat: riwayat_of(&st.db, &s.id).await,
        prestasi,
        pelanggaran,
        pkl: pkl_of(&st.db, &s.id).await,
        ukk: ukk_of(&st.db, &s.id).await,
        mutasi: mutasi_of(&st.db, &s.id).await,
        kelulusan: kelulusan_of(&st.db, &s.id).await,
        dokumen: dokumen_of(&st.db, &s.id).await,
        total_poin,
        catatan_wali: catatan_wali_of(&st.db, &s.id).await,
        catatan_bk: if user.is_bk() || user.is_kepsek() {
            catatan_bk_of(&st.db, &s.id).await
        } else {
            Vec::new()
        },
        rombel_opts: rombel_opts(&st, &user.sekolah_id).await,
        akun_siswa_label,
        nilai_rows,
        nilai_mapel_options,
        guru_options: crate::handlers::guru::guru_options(&st, &user.sekolah_id).await,
        ta_options: crate::handlers::guru::ta_options(&st, &user.sekolah_id).await,
        jurnal_rows,
        industri_options,
        rekap_terbaru,
        tagihan_rows,
        ada_tunggakan,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BiodataForm {
    pub nis: String,
    pub nisn: String,
    pub nama: String,
    pub tempat_lahir: String,
    pub tanggal_lahir: String,
    pub jenis_kelamin: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub email: String,
    pub gol_darah: String,
    pub tinggi_badan: String,
    pub berat_badan: String,
    pub bahasa_rumah: String,
    pub anak_ke: String,
    pub jumlah_saudara: String,
    pub keterangan_kesehatan: String,
}

pub async fn form_edit(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return detail_redirect(&s.id, "Data terkunci+atau+anda+tidak+berhak+mengedit");
    }
    html_response(SiswaEditTemplate {
        shell: shell_for(&st.db, &user, "Ubah Biodata Siswa", None).await,
        v: FormValues {
            nomor_induk: s.nomor_induk.clone(),
            nis: s.nis.clone(),
            nisn: s.nisn.clone(),
            nama: s.nama.clone(),
            tempat_lahir: s.tempat_lahir.clone(),
            tanggal_lahir: s.tanggal_lahir.clone(),
            jenis_kelamin: s.jenis_kelamin.clone(),
            agama: s.agama.clone(),
            alamat: s.alamat.clone(),
            telepon: s.telepon.clone(),
            email: s.email.clone(),
            gol_darah: s.gol_darah.clone(),
            bahasa_rumah: s.bahasa_rumah.clone(),
            keterangan_kesehatan: s.keterangan_kesehatan.clone(),
        },
        siswa_id: s.id.clone(),
        error: None,
    })
}

pub async fn update(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<BiodataForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return detail_redirect(&s.id, "Data+terkunci+atau+anda+tidak+berhak+mengedit");
    }
    let nisn = f.nisn.trim().to_string();
    if f.nama.trim().is_empty() {
        return detail_redirect(&s.id, "Nama+wajib+diisi");
    }
    if !nisn.is_empty() && !crate::models::valid_nisn(&nisn) {
        return detail_redirect(&s.id, "NISN+harus+10+digit+angka");
    }
    if !nisn.is_empty() && nisn != s.nisn {
        let rows = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nisn = $2 AND id <> $3",
        ))
        .bind(&user.sekolah_id)
        .bind(&nisn)
        .bind(&s.id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let n = rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
        if n > 0 {
            return detail_redirect(&s.id, "NISN+sudah+digunakan+siswa+lain");
        }
    }
    let binds: Vec<BV> = vec![
        BV::O(non_empty(&f.nis)),
        BV::O(if nisn.is_empty() { None } else { Some(nisn.clone()) }),
        BV::S(f.nama.trim().to_string()),
        BV::O(non_empty(&f.tempat_lahir)),
        BV::O(non_empty(&f.tanggal_lahir)),
        BV::S(if f.jenis_kelamin.trim().is_empty() { "L".into() } else { f.jenis_kelamin.trim().to_string() }),
        BV::O(non_empty(&f.agama)),
        BV::O(non_empty(&f.alamat)),
        BV::O(non_empty(&f.telepon)),
        BV::O(non_empty(&f.email)),
        BV::O(non_empty(&f.gol_darah)),
        BV::N(parse_opt_i64(&f.tinggi_badan)),
        BV::N(parse_opt_i64(&f.berat_badan)),
        BV::O(non_empty(&f.bahasa_rumah)),
        BV::N(parse_opt_i64(&f.anak_ke)),
        BV::N(parse_opt_i64(&f.jumlah_saudara)),
        BV::O(non_empty(&f.keterangan_kesehatan)),
        BV::S(now_str()),
        BV::S(s.id.clone()),
        BV::S(user.sekolah_id.clone()),
    ];
    let _ = sqlx::query(&st.db.q(
        "UPDATE siswa SET nis=$1, nisn=$2, nama=$3, tempat_lahir=$4, tanggal_lahir=$5, jenis_kelamin=$6, agama=$7, alamat=$8, telepon=$9, email=$10, gol_darah=$11, tinggi_badan=$12, berat_badan=$13, bahasa_rumah=$14, anak_ke=$15, jumlah_saudara=$16, keterangan_kesehatan=$17, updated_at=$18 WHERE id=$19 AND sekolah_id=$20",
    ))
    .with_args(&binds)
    .execute(&st.db.pool)
    .await;
    audit(
        &st.db,
        &user.sekolah_id,
        &user.user_id,
        &user.nama,
        "ubah_biodata",
        "siswa",
        &s.id,
        &f.nama.trim().to_string(),
    )
    .await;
    detail_redirect(&s.id, "Biodata berhasil diperbarui")
}

pub async fn unlock(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !user.can_unlock() {
        return forbidden();
    }
    if !s.locked() {
        return detail_redirect(&s.id, "Data+siswa+sudah+aktif");
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE siswa SET status = $1, updated_at = $2 WHERE id = $3 AND sekolah_id = $4",
    ))
    .bind("Aktif")
    .bind(now_str())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    audit(
        &st.db,
        &user.sekolah_id,
        &user.user_id,
        &user.nama,
        "buka_kunci",
        "siswa",
        &s.id,
        &format!("Status {} dibuka kembali menjadi Aktif", s.status),
    )
    .await;
    detail_redirect(&s.id, "Kunci arsip dibuka. Data kembali dapat diubah.")
}

// ---------- Orang tua ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct OrangTuaForm {
    pub siswa_id: String,
    pub hubungan: String,
    pub nama: String,
    pub nik: String,
    pub pendidikan: String,
    pub pekerjaan: String,
    pub penghasilan: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub keterangan: String,
}

pub async fn add_orangtua(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<OrangTuaForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return detail_redirect(&s.id, "Nama+orang+tua+wajib+diisi");
    }
    insert_orangtua(
        &st,
        &s.id,
        &OrtuaInput {
            hubungan: if f.hubungan.trim().is_empty() { "Wali".into() } else { f.hubungan.trim().to_string() },
            nama: f.nama.clone(),
            nik: f.nik.clone(),
            pendidikan: f.pendidikan.clone(),
            pekerjaan: f.pekerjaan.clone(),
            penghasilan: f.penghasilan.clone(),
            agama: f.agama.clone(),
            alamat: f.alamat.clone(),
            telepon: f.telepon.clone(),
            keterangan: f.keterangan.clone(),
        },
    )
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_orangtua", "siswa", &s.id, &format!("{} - {}", f.hubungan, f.nama)).await;
    detail_redirect(&s.id, "Data orang tua/wali ditambahkan")
}

async fn load_child_siswa(st: &AppState, user: &AuthUser, table: &str, child_id: &str) -> Option<Siswa> {
    let sql = format!("SELECT siswa_id FROM {} WHERE id = $1", table);
    let rows = sqlx::query(&st.db.q(&sql))
        .bind(child_id)
        .fetch_all(&st.db.pool)
        .await
        .ok()?;
    let r = rows.into_iter().next()?;
    let sid = crate::db::col_s(&r, "siswa_id");
    load_siswa(&st.db, &user.sekolah_id, &sid).await
}

pub async fn update_orangtua(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<OrangTuaForm>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "orang_tua", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE orang_tua SET hubungan=$1, nama=$2, nik=$3, pendidikan=$4, pekerjaan=$5, penghasilan=$6, agama=$7, alamat=$8, telepon=$9, keterangan=$10 WHERE id=$11",
    ))
    .bind(if f.hubungan.trim().is_empty() { "Wali" } else { f.hubungan.trim() })
    .bind(non_empty(&f.nama))
    .bind(non_empty(&f.nik))
    .bind(non_empty(&f.pendidikan))
    .bind(non_empty(&f.pekerjaan))
    .bind(non_empty(&f.penghasilan))
    .bind(non_empty(&f.agama))
    .bind(non_empty(&f.alamat))
    .bind(non_empty(&f.telepon))
    .bind(non_empty(&f.keterangan))
    .bind(&id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ubah_orangtua", "siswa", &s.id, &f.nama).await;
    detail_redirect(&s.id, "Data orang tua/wali diperbarui")
}

pub async fn delete_orangtua(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "orang_tua", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM orang_tua WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_orangtua", "siswa", &s.id, "Menghapus data orang tua/wali").await;
    detail_redirect(&s.id, "Data orang tua/wali dihapus")
}

// ---------- Pendidikan sebelumnya ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PendidikanForm {
    pub jenjang: String,
    pub nama_sekolah: String,
    pub alamat: String,
    pub tahun_lulus: String,
    pub nomor_ijazah: String,
}

pub async fn add_pendidikan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PendidikanForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    if f.nama_sekolah.trim().is_empty() {
        return detail_redirect(&s.id, "Nama+sekolah+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO pendidikan_sebelumnya (id, siswa_id, jenjang, nama_sekolah, alamat, tahun_lulus, nomor_ijazah) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(non_empty(&f.jenjang).unwrap_or_else(|| "SMP/MTs".to_string()))
    .bind(non_empty(&f.nama_sekolah))
    .bind(non_empty(&f.alamat))
    .bind(parse_opt_i64(&f.tahun_lulus))
    .bind(non_empty(&f.nomor_ijazah))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_pendidikan", "siswa", &s.id, &f.nama_sekolah).await;
    detail_redirect(&s.id, "Riwayat pendidikan ditambahkan")
}

pub async fn update_pendidikan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PendidikanForm>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "pendidikan_sebelumnya", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE pendidikan_sebelumnya SET jenjang=$1, nama_sekolah=$2, alamat=$3, tahun_lulus=$4, nomor_ijazah=$5 WHERE id=$6",
    ))
    .bind(non_empty(&f.jenjang).unwrap_or_else(|| "SMP/MTs".to_string()))
    .bind(non_empty(&f.nama_sekolah))
    .bind(non_empty(&f.alamat))
    .bind(parse_opt_i64(&f.tahun_lulus))
    .bind(non_empty(&f.nomor_ijazah))
    .bind(&id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ubah_pendidikan", "siswa", &s.id, &f.nama_sekolah).await;
    detail_redirect(&s.id, "Riwayat pendidikan diperbarui")
}

pub async fn delete_pendidikan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "pendidikan_sebelumnya", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM pendidikan_sebelumnya WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_pendidikan", "siswa", &s.id, "Menghapus riwayat pendidikan").await;
    detail_redirect(&s.id, "Riwayat pendidikan dihapus")
}

// ---------- Prestasi & pelanggaran ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PrestasiForm {
    pub tanggal: String,
    pub nama: String,
    pub tingkat: String,
    pub penyelenggara: String,
    pub keterangan: String,
}

pub async fn add_prestasi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PrestasiForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_catatan(&user, &s) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return detail_redirect(&s.id, "Nama+prestasi+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO prestasi (id, siswa_id, tanggal, nama, tingkat, penyelenggara, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(non_empty(&f.tanggal))
    .bind(non_empty(&f.nama))
    .bind(non_empty(&f.tingkat))
    .bind(non_empty(&f.penyelenggara))
    .bind(non_empty(&f.keterangan))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_prestasi", "siswa", &s.id, &f.nama).await;
    detail_redirect(&s.id, "Prestasi ditambahkan")
}

pub async fn delete_prestasi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "prestasi", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_catatan(&user, &s) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM prestasi WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_prestasi", "siswa", &s.id, "Menghapus prestasi").await;
    detail_redirect(&s.id, "Prestasi dihapus")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PelanggaranForm {
    pub tanggal: String,
    pub jenis: String,
    pub keterangan: String,
    pub sanksi: String,
    pub poin: String,
}

pub async fn add_pelanggaran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PelanggaranForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_catatan(&user, &s) {
        return forbidden();
    }
    if f.jenis.trim().is_empty() {
        return detail_redirect(&s.id, "Jenis+pelanggaran+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO pelanggaran (id, siswa_id, tanggal, jenis, keterangan, sanksi, poin, dilaporkan_oleh) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(non_empty(&f.tanggal))
    .bind(non_empty(&f.jenis))
    .bind(non_empty(&f.keterangan))
    .bind(non_empty(&f.sanksi))
    .bind(parse_opt_i64(&f.poin).unwrap_or(0))
    .bind(&user.nama)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_pelanggaran", "siswa", &s.id, &f.jenis).await;
    // Notifikasi risiko: total poin mencapai ambang 20 -> BK dan wali kelas rombel.
    let sum_rows = sqlx::query(&st.db.q(
        "SELECT COALESCE(SUM(poin),0) AS tp FROM pelanggaran WHERE siswa_id = $1",
    ))
    .bind(&s.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let total_poin: i64 = sum_rows.into_iter().next().map(|r| col_i(&r, "tp")).unwrap_or(0);
    if total_poin >= 20 {
        super::notify_role(
            &st.db,
            &user.sekolah_id,
            "guru_bk",
            "Siswa berpoin tinggi",
            &format!("{} telah mencapai total poin pelanggaran {} dan perlu pendampingan BK.", s.nama, total_poin),
        )
        .await;
        let wrows = sqlx::query(&st.db.q("SELECT wali_user_id FROM rombel WHERE id = $1"))
            .bind(&s.rombel_id)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
        if let Some(wid) = wrows
            .into_iter()
            .next()
            .and_then(|r| crate::db::col_so(&r, "wali_user_id"))
        {
            super::notify(
                &st.db,
                &user.sekolah_id,
                &wid,
                "Poin pelanggaran kelas",
                &format!("Siswa {} di kelas Anda mencapai poin pelanggaran {}.", s.nama, total_poin),
            )
            .await;
        }
    }
    detail_redirect(&s.id, "Catatan pelanggaran ditambahkan")
}

pub async fn delete_pelanggaran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "pelanggaran", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_catatan(&user, &s) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM pelanggaran WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_pelanggaran", "siswa", &s.id, "Menghapus catatan pelanggaran").await;
    detail_redirect(&s.id, "Catatan pelanggaran dihapus")
}

// ---------- Jurnal PKL (Fase 3) ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JurnalForm {
    pub pkl_id: String,
    pub tanggal: String,
    pub kegiatan: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
}

pub async fn add_jurnal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<JurnalForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    if f.kegiatan.trim().is_empty() || f.pkl_id.trim().is_empty() {
        return detail_redirect(&s.id, "Isi+kegiatan+jurnal+dan+pilih+data+PKL");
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
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_jurnal_pkl", "siswa", &s.id, "Jurnal PKL").await;
    detail_redirect(&s.id, "Jurnal PKL ditambahkan")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JurnalSetujuForm {
    pub komentar: String,
}

pub async fn setujui_jurnal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<JurnalSetujuForm>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "jurnal_pkl", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    let industri_allowed = if user.role == "industri" {
        let irows = sqlx::query(&st.db.q(
            "SELECT i.user_id AS iuser FROM jurnal_pkl j \
             JOIN pkl p ON p.id = j.pkl_id \
             LEFT JOIN industri_pkl i ON i.id = p.industri_id \
             WHERE j.id = $1",
        ))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        irows
            .into_iter()
            .next()
            .and_then(|r| crate::db::col_so(&r, "iuser"))
            .map(|u| u == user.user_id)
            .unwrap_or(false)
    } else {
        false
    };
    if !(can_mutasi(&user, &s) || industri_allowed) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE jurnal_pkl SET disetujui = 1, komentar_guru = $1 WHERE id = $2",
    ))
    .bind(non_empty(&f.komentar))
    .bind(&id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "setujui_jurnal_pkl", "siswa", &s.id, "Menyetujui jurnal PKL").await;
    detail_redirect(&s.id, "Jurnal PKL disetujui guru pembimbing")
}

pub async fn delete_jurnal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "jurnal_pkl", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM jurnal_pkl WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_jurnal_pkl", "siswa", &s.id, "Menghapus jurnal PKL").await;
    detail_redirect(&s.id, "Jurnal PKL dihapus")
}

// ---------- PKL & UKK ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PklForm {
    pub industri_id: String,
    pub industri: String,
    pub alamat_industri: String,
    pub pembimbing_industri: String,
    pub guru_pembimbing: String,
    pub mulai: String,
    pub selesai: String,
    pub nilai: String,
    pub keterangan: String,
}

pub async fn add_pkl(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PklForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    if f.industri.trim().is_empty() {
        return detail_redirect(&s.id, "Nama+industri+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO pkl (id, siswa_id, industri, alamat_industri, pembimbing_industri, guru_pembimbing, mulai, selesai, nilai, keterangan, industri_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(non_empty(&f.industri))
    .bind(non_empty(&f.alamat_industri))
    .bind(non_empty(&f.pembimbing_industri))
    .bind(non_empty(&f.guru_pembimbing))
    .bind(non_empty(&f.mulai))
    .bind(non_empty(&f.selesai))
    .bind(non_empty(&f.nilai))
    .bind(non_empty(&f.keterangan))
    .bind(non_empty(&f.industri_id))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_pkl", "siswa", &s.id, &f.industri).await;
    if f.nilai.trim().is_empty() {
        super::notify_role(
            &st.db,
            &user.sekolah_id,
            "wakasis",
            "PKL belum dinilai",
            &format!("PKL {} di {} belum memiliki nilai. Mohon ditindaklanjuti.", s.nama, f.industri),
        )
        .await;
    }
    detail_redirect(&s.id, "Data PKL ditambahkan")
}

pub async fn delete_pkl(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "pkl", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM pkl WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_pkl", "siswa", &s.id, "Menghapus data PKL").await;
    detail_redirect(&s.id, "Data PKL dihapus")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UkkForm {
    pub skema: String,
    pub lsp: String,
    pub tanggal: String,
    pub hasil: String,
    pub nomor_sertifikat: String,
    pub nilai: String,
}

pub async fn add_ukk(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<UkkForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    if f.skema.trim().is_empty() {
        return detail_redirect(&s.id, "Skema+UKK+wajib+diisi");
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO ukk (id, siswa_id, skema, lsp, tanggal, hasil, nomor_sertifikat, nilai) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(non_empty(&f.skema))
    .bind(non_empty(&f.lsp))
    .bind(non_empty(&f.tanggal))
    .bind(non_empty(&f.hasil))
    .bind(non_empty(&f.nomor_sertifikat))
    .bind(non_empty(&f.nilai))
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_ukk", "siswa", &s.id, &f.skema).await;
    detail_redirect(&s.id, "Data UKK/sertifikasi ditambahkan")
}

pub async fn delete_ukk(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "ukk", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM ukk WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_ukk", "siswa", &s.id, "Menghapus data UKK").await;
    detail_redirect(&s.id, "Data UKK dihapus")
}

// ---------- Mutasi & kelulusan ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MutasiForm {
    pub jenis: String,
    pub tanggal: String,
    pub sekolah_lawan: String,
    pub alasan: String,
    pub nomor_surat: String,
    pub keterangan: String,
}

pub async fn add_mutasi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<MutasiForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_mutasi(&user, &s) {
        return forbidden();
    }
    let jenis = if f.jenis.trim() == "Masuk" { "Masuk" } else { "Keluar" };
    let tanggal = {
        let t = f.tanggal.trim().to_string();
        if t.is_empty() { crate::db::today_str() } else { t }
    };
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO mutasi (id, siswa_id, jenis, tanggal, sekolah_lawan, alasan, nomor_surat, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(jenis)
    .bind(&tanggal)
    .bind(non_empty(&f.sekolah_lawan))
    .bind(non_empty(&f.alasan))
    .bind(non_empty(&f.nomor_surat))
    .bind(non_empty(&f.keterangan))
    .execute(&st.db.pool)
    .await;
    if jenis == "Keluar" {
        let _ = sqlx::query(&st.db.q(
            "UPDATE siswa SET status = $1, updated_at = $2 WHERE id = $3 AND sekolah_id = $4",
        ))
        .bind("Mutasi Keluar")
        .bind(now_str())
        .bind(&s.id)
        .bind(&user.sekolah_id)
        .execute(&st.db.pool)
        .await;
        let _ = sqlx::query(&st.db.q(
            "UPDATE siswa_kelas_history SET status = $1, berlaku_sampai = $2 WHERE siswa_id = $3 AND berlaku_sampai IS NULL",
        ))
        .bind("Mutasi Keluar")
        .bind(&tanggal)
        .bind(&s.id)
        .execute(&st.db.pool)
        .await;
        // Fase 5: akun portal siswa yang keluar sekolah dinonaktifkan.
        let _ = sqlx::query(&st.db.q(
            "UPDATE users SET aktif = 0 WHERE siswa_id = $1 AND sekolah_id = $2",
        ))
        .bind(&s.id)
        .bind(&user.sekolah_id)
        .execute(&st.db.pool)
        .await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "mutasi", "siswa", &s.id, &format!("Mutasi {} - {}", jenis, f.sekolah_lawan)).await;
    if jenis == "Keluar" {
        detail_redirect(&s.id, "Siswa dicatat mutasi keluar dan buku induk terkunci")
    } else {
        detail_redirect(&s.id, "Mutasi masuk dicatat")
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KelulusanForm {
    pub tahun: String,
    pub tanggal_lulus: String,
    pub nomor_ijazah: String,
    pub nomor_transkrip: String,
    pub predikat: String,
    pub tindak_lanjut: String,
}

pub async fn add_kelulusan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<KelulusanForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_kelulusan(&user, &s) {
        return forbidden();
    }
    let tahun = parse_opt_i64(&f.tahun).unwrap_or_else(today_year);
    let tanggal = {
        let t = f.tanggal_lulus.trim().to_string();
        if t.is_empty() { crate::db::today_str() } else { t }
    };
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO kelulusan (id, siswa_id, tahun, tanggal_lulus, nomor_ijazah, nomor_transkrip, predikat, tindak_lanjut) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(tahun)
    .bind(&tanggal)
    .bind(non_empty(&f.nomor_ijazah))
    .bind(non_empty(&f.nomor_transkrip))
    .bind(non_empty(&f.predikat))
    .bind(non_empty(&f.tindak_lanjut))
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE siswa SET status = $1, updated_at = $2 WHERE id = $3 AND sekolah_id = $4",
    ))
    .bind("Lulus")
    .bind(now_str())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE siswa_kelas_history SET status = $1, berlaku_sampai = $2 WHERE siswa_id = $3 AND berlaku_sampai IS NULL",
    ))
    .bind("Lulus")
    .bind(&tanggal)
    .bind(&s.id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "kelulusan", "siswa", &s.id, &format!("Lulus tahun {} - Ijazah {}", tahun, f.nomor_ijazah)).await;
    detail_redirect(&s.id, "Kelulusan dicatat dan buku induk terkunci sebagai arsip")
}

// ---------- Dokumen ----------

pub async fn upload_dokumen(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_dokumen(&user, &s) {
        return forbidden();
    }
    let mut jenis = "Dokumen".to_string();
    let mut file: Option<(String, Vec<u8>, String)> = None;
    while let Some(field) = multipart.next_field().await.ok().flatten() {
        match field.name() {
            Some("jenis") => {
                if let Ok(t) = field.text().await {
                    if !t.trim().is_empty() {
                        jenis = t.trim().to_string();
                    }
                }
            }
            Some("file") => {
                let filename = field.file_name().unwrap_or("berkas").to_string();
                let mime = field
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .to_string();
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_UPLOAD {
                            return detail_redirect(&s.id, "Ukuran berkas melebihi 5 MB");
                        }
                        file = Some((filename, bytes.to_vec(), mime));
                    }
                    Err(_) => return detail_redirect(&s.id, "Gagal+membaca+berkas+unggahan"),
                }
            }
            _ => {}
        }
    }
    let (filename, bytes, mime) = match file {
        Some(v) => v,
        None => return detail_redirect(&s.id, "Pilih+berkas+terlebih+dahulu"),
    };
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if !["pdf", "jpg", "jpeg", "png"].contains(&ext.as_str()) {
        return detail_redirect(&s.id, "Format+berkas+hanya+PDF/JPG/PNG");
    }
    let stored = format!("{}.{}", new_id(), ext);
    let path = std::path::Path::new(&st.upload_dir).join(&stored);
    if let Err(e) = tokio::fs::write(&path, &bytes).await {
        eprintln!("Gagal simpan berkas: {:?}", e);
        return detail_redirect(&s.id, "Gagal+menyimpan+berkas");
    }
    let ukuran = bytes.len() as i64;
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO dokumen (id, siswa_id, sekolah_id, jenis, nama_asli, nama_file, mime, ukuran, uploaded_by, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .bind(&jenis)
    .bind(&filename)
    .bind(&stored)
    .bind(&mime)
    .bind(ukuran)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "unggah_dokumen", "siswa", &s.id, &format!("{} - {}", jenis, filename)).await;
    detail_redirect(&s.id, "Dokumen berhasil diarsipkan")
}

pub async fn download_dokumen(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let rows = sqlx::query(&st.db.q("SELECT * FROM dokumen WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let doc = match rows.into_iter().next() {
        Some(r) => crate::models::Dokumen::from_row(&r),
        None => return err_response(StatusCode::NOT_FOUND, "Dokumen tidak ditemukan."),
    };
    let s = match load_child_siswa(&st, &user, "dokumen", &doc.id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_view_siswa(&user, &s) {
        return forbidden();
    }
    let path = std::path::Path::new(&st.upload_dir).join(&doc.nama_file);
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, if doc.mime.is_empty() { "application/octet-stream" } else { &doc.mime })
            .header(header::CONTENT_DISPOSITION, format!("inline; filename=\"{}\"", doc.nama_file))
            .body(axum::body::Body::from(bytes))
            .unwrap_or_else(|_| err_response(StatusCode::INTERNAL_SERVER_ERROR, "Gagal membuka dokumen.")),
        Err(_) => err_response(StatusCode::NOT_FOUND, "Berkas fisik tidak ditemukan di server."),
    }
}

pub async fn delete_dokumen(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_child_siswa(&st, &user, "dokumen", &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_dokumen(&user, &s) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q("SELECT nama_file FROM dokumen WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    if let Some(r) = rows.into_iter().next() {
        let stored = crate::db::col_s(&r, "nama_file");
        let path = std::path::Path::new(&st.upload_dir).join(&stored);
        let _ = tokio::fs::remove_file(path).await;
    }
    let _ = sqlx::query(&st.db.q("DELETE FROM dokumen WHERE id = $1"))
        .bind(&id)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "hapus_dokumen", "siswa", &s.id, "Menghapus dokumen arsip").await;
    detail_redirect(&s.id, "Dokumen dihapus")
}

// ---------- Pindah rombel (Fase 2) ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PindahRombelForm {
    pub rombel_id: String,
}

pub async fn pindah_rombel(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<PindahRombelForm>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !(user.is_tu() && !s.locked()) {
        return forbidden();
    }
    let target_id = f.rombel_id.trim().to_string();
    if target_id.is_empty() || target_id == s.rombel_id {
        return detail_redirect(&s.id, "Pilih+rombel+tujuan+yang+berbeda");
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM rombel WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&target_id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let trow = match rows.into_iter().next() {
        Some(r) => r,
        None => return detail_redirect(&s.id, "Rombel+tujuan+tidak+ditemukan"),
    };
    let target = Rombel::from_row(&trow);
    let today = crate::db::today_str();
    let _ = sqlx::query(&st.db.q(
        "UPDATE siswa_kelas_history SET status = $1, berlaku_sampai = $2 WHERE siswa_id = $3 AND berlaku_sampai IS NULL",
    ))
    .bind("Pindah Rombel")
    .bind(&today)
    .bind(&s.id)
    .execute(&st.db.pool)
    .await;
    let binds: Vec<BV> = vec![
        BV::O(Some(target_id.clone())),
        BV::O(Some(target.jurusan_id.clone())),
        BV::I(target.tingkat),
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
        "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(new_id())
    .bind(&s.id)
    .bind(&user.sekolah_id)
    .bind(&target.tahun_ajaran_id)
    .bind(&target_id)
    .bind(&target.jurusan_id)
    .bind(target.tingkat)
    .bind(&target.wali_nama)
    .bind("Aktif")
    .bind("Pindah rombel oleh TU")
    .bind(&today)
    .bind(Option::<String>::None)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(
        &st.db,
        &user.sekolah_id,
        &user.user_id,
        &user.nama,
        "pindah_rombel",
        "siswa",
        &s.id,
        &format!("{} -> {}", s.rombel_nama, target.nama),
    )
    .await;
    detail_redirect(&s.id, "Siswa dipindahkan ke rombel baru; riwayat kelas tercatat")
}

// ---------- Cetak ----------

pub async fn cetak_single(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return not_found_siswa(),
    };
    if !can_view_siswa(&user, &s) {
        return forbidden();
    }
    let bundle = super::bundle_of(&st.db, &s, &user).await;
    html_response(CetakTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        bundles: vec![bundle],
        tanggal_cetak: crate::db::today_str(),
    })
}

pub async fn cetak_angkatan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let tahun: i64 = params
        .get("tahun")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(today_year);
    let (sql, binds): (String, Vec<BV>) = if let Some(rombel) = user.scoped_rombel() {
        (
            format!(
                "{} WHERE s.sekolah_id = $1 AND s.tahun_masuk = $2 AND s.rombel_id = $3 ORDER BY j.nama, s.tingkat, s.nama LIMIT 500",
                SISWA_SELECT
            ),
            vec![
                BV::S(user.sekolah_id.clone()),
                BV::I(tahun),
                BV::S(rombel),
            ],
        )
    } else {
        (
            format!(
                "{} WHERE s.sekolah_id = $1 AND s.tahun_masuk = $2 ORDER BY j.nama, s.tingkat, s.nama LIMIT 500",
                SISWA_SELECT
            ),
            vec![BV::S(user.sekolah_id.clone()), BV::I(tahun)],
        )
    };
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let mut bundles = Vec::new();
    for r in &rows {
        let s = Siswa::from_row(r);
        bundles.push(super::bundle_of(&st.db, &s, &user).await);
    }
    if bundles.is_empty() {
        return err_response(
            StatusCode::NOT_FOUND,
            &format!("Tidak ada siswa untuk angkatan {}.", tahun),
        );
    }
    html_response(CetakTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        bundles,
        tanggal_cetak: crate::db::today_str(),
    })
}
