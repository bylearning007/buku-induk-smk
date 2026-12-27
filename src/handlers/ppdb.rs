use super::{
    err_response, flash_of, html_response, load_sekolah, non_empty, today_year, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{PpdbPendaftar, Sekolah, PENDAFTAR_SELECT};
use crate::views::{
    shell_for, BerkasView, FunnelView, GelombangView, Opt, PpdbAdminTemplate, PpdbCekTemplate,
    PpdbDaftarTemplate, PpdbDetailTemplate, PpdbJurusanPublik, PpdbPublikTemplate,
};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

pub fn ppdb_status_class(status: &str) -> &'static str {
    match status {
        "Menunggu Verifikasi" => "badge-amber",
        "Terverifikasi" => "badge-blue",
        "Diterima" => "badge-green",
        "Daftar Ulang" => "badge-green",
        "Tidak Diterima" => "badge-gray",
        _ => "badge-gray",
    }
}

async fn first_sekolah(st: &AppState) -> Option<Sekolah> {
    let rows = sqlx::query(&st.db.q("SELECT id FROM sekolah ORDER BY created_at LIMIT 1"))
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let id = rows.into_iter().next().map(|r| crate::db::col_s(&r, "id"))?;
    Some(load_sekolah(&st.db, &id).await)
}

async fn gelombang_aktif(st: &AppState, sekolah_id: &str) -> Option<(String, String, String, String, String)> {
    let rows = sqlx::query(&st.db.q(
        "SELECT id, nama, tahun_ajaran_id, tanggal_mulai, tanggal_selesai FROM ppdb_gelombang \
         WHERE sekolah_id = $1 AND aktif = 1 ORDER BY created_at DESC LIMIT 1",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| {
        (
            crate::db::col_s(&r, "id"),
            crate::db::col_s(&r, "nama"),
            crate::db::col_s(&r, "tahun_ajaran_id"),
            crate::db::col_s(&r, "tanggal_mulai"),
            crate::db::col_s(&r, "tanggal_selesai"),
        )
    })
}

async fn jurusan_options(st: &AppState, sekolah_id: &str) -> Vec<Opt> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} - {}",
                crate::db::col_s(r, "kode"),
                crate::db::col_s(r, "nama")
            ),
        })
        .collect()
}

// ---------- Publik ----------

pub async fn publik(State(st): State<Arc<AppState>>) -> Response {
    let sekolah = match first_sekolah(&st).await {
        Some(s) => s,
        None => return err_response(StatusCode::NOT_FOUND, "Data sekolah belum tersedia."),
    };
    let gel = gelombang_aktif(&st, &sekolah.id).await;
    let mut jurusan_rows: Vec<PpdbJurusanPublik> = Vec::new();
    let jrows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(&sekolah.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    for r in &jrows {
        let jid = crate::db::col_s(r, "id");
        let (kuota, terisi) = if let Some((gid, _, _, _, _)) = &gel {
            let krows = sqlx::query(&st.db.q(
                "SELECT COALESCE(SUM(kuota),0) AS c FROM ppdb_kuota WHERE gelombang_id = $1 AND jurusan_id = $2",
            ))
            .bind(gid)
            .bind(&jid)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let kuota = krows.into_iter().next().map(|x| col_i(&x, "c")).unwrap_or(0);
            let trows = sqlx::query(&st.db.q(
                "SELECT COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1 AND jurusan_id = $2 AND (status = 'Diterima' OR status = 'Daftar Ulang')",
            ))
            .bind(gid)
            .bind(&jid)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let terisi = trows.into_iter().next().map(|x| col_i(&x, "c")).unwrap_or(0);
            (kuota, terisi)
        } else {
            (0, 0)
        };
        jurusan_rows.push(PpdbJurusanPublik {
            kode: crate::db::col_s(r, "kode"),
            nama: crate::db::col_s(r, "nama"),
            kuota,
            sisa: (kuota - terisi).max(0),
        });
    }
    let (ada, nama_gel, info) = match &gel {
        Some((_, nama, _, mulai, selesai)) => (
            true,
            nama.clone(),
            format!("Pendaftaran dibuka {} s.d. {}", mulai, selesai),
        ),
        None => (false, String::new(), "Pendaftaran belum dibuka.".to_string()),
    };
    html_response(PpdbPublikTemplate {
        sekolah,
        ada_gelombang: ada,
        nama_gelombang: nama_gel,
        info_gelombang: info,
        jurusan_rows,
    })
}

pub async fn daftar_page(
    State(st): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let sekolah = match first_sekolah(&st).await {
        Some(s) => s,
        None => return err_response(StatusCode::NOT_FOUND, "Data sekolah belum tersedia."),
    };
    let gel = gelombang_aktif(&st, &sekolah.id).await;
    let (gelombang_id, error) = match &gel {
        Some((id, _, _, _, _)) => (
            id.clone(),
            params.get("err").cloned().map(|e| super::url_decode_minimal(&e)),
        ),
        None => (
            String::new(),
            Some("Pendaftaran belum dibuka. Silakan kembali lagi.".to_string()),
        ),
    };
    html_response(PpdbDaftarTemplate {
        sekolah: sekolah.clone(),
        jurusan_options: jurusan_options(&st, &sekolah.id).await,
        gelombang_id,
        error,
    })
}

const MAX_BERKAS: usize = 5 * 1024 * 1024;

pub async fn daftar_submit(
    State(st): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Response {
    let sekolah = match first_sekolah(&st).await {
        Some(s) => s,
        None => return err_response(StatusCode::NOT_FOUND, "Data sekolah belum tersedia."),
    };
    let mut fields: HashMap<String, String> = HashMap::new();
    let mut files: Vec<(String, Vec<u8>, String)> = Vec::new();
    while let Some(field) = multipart.next_field().await.ok().flatten() {
        let fname = field.name().map(|s| s.to_string());
        match fname.as_deref() {
            Some("file") => {
                let filename = field.file_name().unwrap_or("berkas").to_string();
                let mime = field.content_type().unwrap_or("application/octet-stream").to_string();
                if let Ok(bytes) = field.bytes().await {
                    if bytes.len() > MAX_BERKAS {
                        return daftar_error(&st, &sekolah, "Ukuran berkas melebihi 5 MB.").await;
                    }
                    files.push((filename, bytes.to_vec(), mime));
                }
            }
            Some(name) => {
                let key = name.to_string();
                if let Ok(t) = field.text().await {
                    fields.insert(key, t);
                }
            }
            None => {}
        }
    }
    let getf = |k: &str| fields.get(k).cloned().unwrap_or_default();
    let gel = match gelombang_aktif(&st, &sekolah.id).await {
        Some(g) => g,
        None => return daftar_error(&st, &sekolah, "Pendaftaran belum dibuka.").await,
    };
    let gelombang_id = getf("gelombang_id");
    if gelombang_id != gel.0 {
        return daftar_error(&st, &sekolah, "Gelombang pendaftaran tidak valid.").await;
    }
    let nama = getf("nama");
    let nisn = getf("nisn");
    if nama.trim().is_empty() {
        return daftar_error(&st, &sekolah, "Nama pendaftar wajib diisi.").await;
    }
    if !nisn.trim().is_empty() && !crate::models::valid_nisn(nisn.trim()) {
        return daftar_error(&st, &sekolah, "NISN harus tepat 10 digit angka.").await;
    }
    if !crate::models::valid_tanggal(getf("tanggal_lahir").trim()) {
        return daftar_error(&st, &sekolah, "Format tanggal lahir harus YYYY-MM-DD.").await;
    }
    let jurusan_id = getf("jurusan_id");
    if jurusan_id.trim().is_empty() {
        return daftar_error(&st, &sekolah, "Pilih jurusan tujuan.").await;
    }
    for (filename, _, _) in &files {
        let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
        if !["pdf", "jpg", "jpeg", "png"].contains(&ext.as_str()) {
            return daftar_error(&st, &sekolah, "Format berkas hanya PDF/JPG/PNG.").await;
        }
    }
    if !nisn.trim().is_empty() {
        let tnisn = nisn.trim().to_string();
        let dup1 = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1 AND nisn = $2",
        ))
        .bind(&gel.0)
        .bind(&tnisn)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if dup1.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
            return daftar_error(&st, &sekolah, "NISN sudah terdaftar pada gelombang ini.").await;
        }
        let dup2 = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nisn = $2",
        ))
        .bind(&sekolah.id)
        .bind(&tnisn)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if dup2.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
            return daftar_error(&st, &sekolah, "NISN sudah tercatat sebagai siswa sekolah ini.").await;
        }
    }

    // Nomor pendaftaran urut per gelombang.
    let crows = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1",
    ))
    .bind(&gel.0)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut seq = crows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) + 1;
    let nomor_daftar = loop {
        let cand = format!("{}-{:04}", today_year(), seq);
        let erows = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1 AND nomor_daftar = $2",
        ))
        .bind(&gel.0)
        .bind(&cand)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if erows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) == 0 {
            break cand;
        }
        seq += 1;
    };

    let pid = new_id();
    let token = new_id();
    let res = sqlx::query(&st.db.q(
        "INSERT INTO ppdb_pendaftar (id, sekolah_id, gelombang_id, nomor_daftar, token_cek, jalur, jurusan_id, nama, nisn, nik, tempat_lahir, tanggal_lahir, jenis_kelamin, agama, alamat, telepon, email, asal_sekolah, nama_ayah, nama_ibu, status, created_at, updated_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23)",
    ))
    .bind(&pid)
    .bind(&sekolah.id)
    .bind(&gel.0)
    .bind(&nomor_daftar)
    .bind(&token)
    .bind(non_empty(&getf("jalur")))
    .bind(non_empty(&jurusan_id))
    .bind(nama.trim())
    .bind(non_empty(&nisn))
    .bind(non_empty(&getf("nik")))
    .bind(non_empty(&getf("tempat_lahir")))
    .bind(non_empty(&getf("tanggal_lahir")))
    .bind(non_empty(&getf("jenis_kelamin")))
    .bind(non_empty(&getf("agama")))
    .bind(non_empty(&getf("alamat")))
    .bind(non_empty(&getf("telepon")))
    .bind(non_empty(&getf("email")))
    .bind(non_empty(&getf("asal_sekolah")))
    .bind(non_empty(&getf("nama_ayah")))
    .bind(non_empty(&getf("nama_ibu")))
    .bind("Menunggu Verifikasi")
    .bind(now_str())
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    if res.is_err() {
        return daftar_error(&st, &sekolah, "Gagal menyimpan pendaftaran. Periksa kembali isian.").await;
    }
    // Simpan berkas unggahan.
    let dir = std::path::Path::new(&st.upload_dir).join("ppdb");
    let _ = tokio::fs::create_dir_all(&dir).await;
    for (filename, bytes, mime) in &files {
        let ext = filename.rsplit('.').next().unwrap_or("bin").to_lowercase();
        let stored = format!("{}.{}", new_id(), ext);
        if tokio::fs::write(dir.join(&stored), bytes).await.is_ok() {
            let _ = sqlx::query(&st.db.q(
                "INSERT INTO ppdb_berkas (id, pendaftar_id, jenis, nama_asli, nama_file, mime, ukuran, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
            ))
            .bind(new_id())
            .bind(&pid)
            .bind("Dokumen Pendaftaran")
            .bind(filename)
            .bind(&stored)
            .bind(mime)
            .bind(bytes.len() as i64)
            .bind(now_str())
            .execute(&st.db.pool)
            .await;
        }
    }
    // Tagihan biaya pendaftaran bila jenisnya dikonfigurasi.
    let jrows = sqlx::query(&st.db.q(
        "SELECT id, nominal FROM jenis_tagihan WHERE sekolah_id = $1 AND konteks = 'pendaftaran' AND aktif = 1 ORDER BY created_at LIMIT 1",
    ))
    .bind(&sekolah.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if let Some(jr) = jrows.into_iter().next() {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO tagihan (id, sekolah_id, siswa_id, pendaftar_id, jenis_tagihan_id, tahun_ajaran_id, periode, nominal, terbit_dari, status, jatuh_tempo, created_by, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        ))
        .bind(new_id())
        .bind(&sekolah.id)
        .bind(Option::<String>::None)
        .bind(&pid)
        .bind(crate::db::col_s(&jr, "id"))
        .bind(&gel.2)
        .bind(&gel.1)
        .bind(col_i(&jr, "nominal"))
        .bind("ppdb")
        .bind("Belum Lunas")
        .bind(Option::<String>::None)
        .bind("PPDB online")
        .bind(now_str())
        .execute(&st.db.pool)
        .await;
    }
    audit(&st.db, &sekolah.id, "", "Publik PPDB", "ppdb_tambah", "ppdb_pendaftar", &pid, &format!("{} ({})", nama.trim(), nomor_daftar)).await;
    super::redirect_to(&format!(
        "/ppdb/cek?no={}&token={}",
        nomor_daftar, token
    ))
}

async fn daftar_error(st: &AppState, sekolah: &Sekolah, msg: &str) -> Response {
    let gel = gelombang_aktif(st, &sekolah.id).await;
    html_response(PpdbDaftarTemplate {
        sekolah: sekolah.clone(),
        jurusan_options: jurusan_options(st, &sekolah.id).await,
        gelombang_id: gel.map(|g| g.0).unwrap_or_default(),
        error: Some(msg.to_string()),
    })
}

pub async fn cek_page(
    State(st): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let sekolah = match first_sekolah(&st).await {
        Some(s) => s,
        None => return err_response(StatusCode::NOT_FOUND, "Data sekolah belum tersedia."),
    };
    let no = params.get("no").cloned().unwrap_or_default();
    let token = params.get("token").cloned().unwrap_or_default();
    if no.is_empty() || token.is_empty() {
        return html_response(PpdbCekTemplate {
            sekolah,
            ditemukan: false,
            nama: String::new(),
            nomor_daftar: String::new(),
            status: String::new(),
            jalur: String::new(),
            jurusan_nama: String::new(),
            catatan: String::new(),
            fee_status: String::new(),
        });
    }
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE p.nomor_daftar = $1 AND p.token_cek = $2 AND p.sekolah_id = $3",
        PENDAFTAR_SELECT
    )))
    .bind(&no)
    .bind(&token)
    .bind(&sekolah.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    match rows.into_iter().next() {
        Some(r) => {
            let p = PpdbPendaftar::from_row(&r);
            let trows = sqlx::query(&st.db.q(
                "SELECT status FROM tagihan WHERE pendaftar_id = $1 ORDER BY created_at DESC LIMIT 1",
            ))
            .bind(&p.id)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let fee_status = trows
                .into_iter()
                .next()
                .map(|x| crate::db::col_s(&x, "status"))
                .unwrap_or_default();
            html_response(PpdbCekTemplate {
                sekolah,
                ditemukan: true,
                nama: p.nama.clone(),
                nomor_daftar: p.nomor_daftar.clone(),
                status: p.status.clone(),
                jalur: p.jalur.clone(),
                jurusan_nama: p.jurusan_nama.clone(),
                catatan: p.catatan.clone(),
                fee_status,
            })
        }
        None => html_response(PpdbCekTemplate {
            sekolah,
            ditemukan: false,
            nama: String::new(),
            nomor_daftar: String::new(),
            status: String::new(),
            jalur: String::new(),
            jurusan_nama: String::new(),
            catatan: String::new(),
            fee_status: String::new(),
        }),
    }
}

// ---------- Admin PPDB ----------

fn can_view_admin(user: &AuthUser) -> bool {
    user.is_tu() || user.is_operator() || user.is_wakasis() || user.is_kepsek()
}

fn can_manage(user: &AuthUser) -> bool {
    user.is_tu() || user.is_operator() || user.is_wakasis()
}

pub async fn admin_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view_admin(&user) {
        return forbidden();
    }
    let sekolah_id = user.sekolah_id.clone();
    let grows = sqlx::query(&st.db.q(
        "SELECT g.*, ta.nama AS ta_nama FROM ppdb_gelombang g \
         LEFT JOIN tahun_ajaran ta ON ta.id = g.tahun_ajaran_id \
         WHERE g.sekolah_id = $1 ORDER BY g.created_at DESC",
    ))
    .bind(&sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let gelombang_rows: Vec<GelombangView> = grows
        .iter()
        .map(|r| GelombangView {
            id: crate::db::col_s(r, "id"),
            nama: crate::db::col_s(r, "nama"),
            ta_nama: crate::db::col_so(r, "ta_nama").unwrap_or_default(),
            tanggal_mulai: crate::db::col_s(r, "tanggal_mulai"),
            tanggal_selesai: crate::db::col_s(r, "tanggal_selesai"),
            aktif_label: if col_i(r, "aktif") != 0 { "Aktif" } else { "-" }.to_string(),
        })
        .collect();
    let f_gelombang = params
        .get("gelombang")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| gelombang_rows.first().map(|g| g.id.clone()).unwrap_or_default());
    let f_status = params.get("status").cloned().unwrap_or_default();

    // Funnel per jurusan untuk gelombang terpilih
    let mut funnel: Vec<FunnelView> = Vec::new();
    if !f_gelombang.is_empty() {
        let jrows = sqlx::query(&st.db.q(
            "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
        ))
        .bind(&sekolah_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        for jr in &jrows {
            let jid = crate::db::col_s(jr, "id");
            let krows = sqlx::query(&st.db.q(
                "SELECT COALESCE(SUM(kuota),0) AS c FROM ppdb_kuota WHERE gelombang_id = $1 AND jurusan_id = $2",
            ))
            .bind(&f_gelombang)
            .bind(&jid)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let kuota = krows.into_iter().next().map(|x| col_i(&x, "c")).unwrap_or(0);
            let srows = sqlx::query(&st.db.q(
                "SELECT status, COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1 AND jurusan_id = $2 GROUP BY status",
            ))
            .bind(&f_gelombang)
            .bind(&jid)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            let (mut total, mut terv, mut diterima, mut du) = (0i64, 0i64, 0i64, 0i64);
            for sr in &srows {
                let c = col_i(sr, "c");
                total += c;
                match crate::db::col_s(sr, "status").as_str() {
                    "Terverifikasi" => terv += c,
                    "Diterima" => diterima += c,
                    "Daftar Ulang" => du += c,
                    _ => {}
                }
            }
            funnel.push(FunnelView {
                jurusan_nama: format!(
                    "{} - {}",
                    crate::db::col_s(jr, "kode"),
                    crate::db::col_s(jr, "nama")
                ),
                kuota,
                total,
                terverifikasi: terv,
                diterima,
                daftar_ulang: du,
                sisa: (kuota - diterima - du).max(0),
            });
        }
    }

    let (sql, binds): (String, Vec<BV>) = if f_gelombang.is_empty() {
        (
            format!(
                "{} WHERE p.sekolah_id = $1 ORDER BY p.created_at DESC LIMIT 200",
                PENDAFTAR_SELECT
            ),
            vec![BV::S(sekolah_id.clone())],
        )
    } else if f_status.is_empty() {
        (
            format!(
                "{} WHERE p.sekolah_id = $1 AND p.gelombang_id = $2 ORDER BY p.created_at DESC LIMIT 200",
                PENDAFTAR_SELECT
            ),
            vec![BV::S(sekolah_id.clone()), BV::S(f_gelombang.clone())],
        )
    } else {
        (
            format!(
                "{} WHERE p.sekolah_id = $1 AND p.gelombang_id = $2 AND p.status = $3 ORDER BY p.created_at DESC LIMIT 200",
                PENDAFTAR_SELECT
            ),
            vec![
                BV::S(sekolah_id.clone()),
                BV::S(f_gelombang.clone()),
                BV::S(f_status.clone()),
            ],
        )
    };
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let pendaftar: Vec<crate::views::PendaftarView> = rows
        .iter()
        .map(|r| {
            let p = PpdbPendaftar::from_row(r);
            crate::views::PendaftarView {
                id: p.id.clone(),
                nomor_daftar: p.nomor_daftar.clone(),
                nama: p.nama.clone(),
                nisn: p.nisn.clone(),
                jalur: p.jalur.clone(),
                jurusan_nama: p.jurusan_nama.clone(),
                status: p.status.clone(),
                status_class: ppdb_status_class(&p.status).to_string(),
                created_at: p.created_at.clone(),
            }
        })
        .collect();

    html_response(PpdbAdminTemplate {
        shell: shell_for(&st.db, &user, "Admin PPDB", flash_of(&params)).await,
        gelombang_options: gelombang_rows
            .iter()
            .map(|g| Opt {
                id: g.id.clone(),
                label: g.nama.clone(),
            })
            .collect(),
        gelombang_rows,
        ta_options: crate::handlers::guru::ta_options(&st, &sekolah_id).await,
        jurusan_options: jurusan_options(&st, &sekolah_id).await,
        funnel,
        rows: pendaftar,
        f_gelombang,
        f_status,
        can_manage: user.is_tu() || user.is_operator(),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GelombangForm {
    pub nama: String,
    pub tahun_ajaran_id: String,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
}

pub async fn create_gelombang(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<GelombangForm>,
) -> Response {
    if !(user.is_tu() || user.is_operator()) {
        return forbidden();
    }
    if f.nama.trim().is_empty() {
        return super::redirect_to("/ppdb-admin?msg=Nama+gelombang+wajib+diisi");
    }
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO ppdb_gelombang (id, sekolah_id, nama, tahun_ajaran_id, tanggal_mulai, tanggal_selesai, aktif, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(f.nama.trim())
    .bind(non_empty(&f.tahun_ajaran_id))
    .bind(non_empty(&f.tanggal_mulai))
    .bind(non_empty(&f.tanggal_selesai))
    .bind(1)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ppdb_gelombang_baru", "ppdb_gelombang", &id, f.nama.trim()).await;
    super::redirect_to(&format!("/ppdb-admin?gelombang={}&msg=Gelombang+ditambahkan", id))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KuotaForm {
    pub gelombang_id: String,
    pub jurusan_id: String,
    pub jalur: String,
    pub kuota: String,
}

pub async fn create_kuota(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<KuotaForm>,
) -> Response {
    if !(user.is_tu() || user.is_operator()) {
        return forbidden();
    }
    let kuota = super::parse_opt_i64(&f.kuota).unwrap_or(0);
    if f.gelombang_id.trim().is_empty() || f.jurusan_id.trim().is_empty() || kuota < 0 {
        return super::redirect_to("/ppdb-admin?msg=Data+kuota+tidak+valid");
    }
    let jalur = non_empty(&f.jalur).unwrap_or_else(|| "Reguler".to_string());
    let erows = sqlx::query(&st.db.q(
        "SELECT id FROM ppdb_kuota WHERE gelombang_id = $1 AND jurusan_id = $2 AND jalur = $3",
    ))
    .bind(f.gelombang_id.trim())
    .bind(f.jurusan_id.trim())
    .bind(&jalur)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if let Some(r) = erows.into_iter().next() {
        let kid = crate::db::col_s(&r, "id");
        let _ = sqlx::query(&st.db.q("UPDATE ppdb_kuota SET kuota = $1 WHERE id = $2"))
            .bind(kuota)
            .bind(&kid)
            .execute(&st.db.pool)
            .await;
    } else {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO ppdb_kuota (id, sekolah_id, gelombang_id, jurusan_id, jalur, kuota) VALUES ($1,$2,$3,$4,$5,$6)",
        ))
        .bind(new_id())
        .bind(&user.sekolah_id)
        .bind(f.gelombang_id.trim())
        .bind(f.jurusan_id.trim())
        .bind(&jalur)
        .bind(kuota)
        .execute(&st.db.pool)
        .await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ppdb_kuota", "ppdb_gelombang", f.gelombang_id.trim(), &format!("{} = {}", jalur, kuota)).await;
    super::redirect_to(&format!("/ppdb-admin?gelombang={}&msg=Kuota+disimpan", f.gelombang_id.trim()))
}

async fn load_pendaftar(st: &AppState, sekolah_id: &str, id: &str) -> Option<PpdbPendaftar> {
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE p.id = $1 AND p.sekolah_id = $2",
        PENDAFTAR_SELECT
    )))
    .bind(id)
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| PpdbPendaftar::from_row(&r))
}

pub async fn detail(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view_admin(&user) {
        return forbidden();
    }
    let p = match load_pendaftar(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pendaftar tidak ditemukan."),
    };
    let brows = sqlx::query(&st.db.q(
        "SELECT * FROM ppdb_berkas WHERE pendaftar_id = $1 ORDER BY created_at",
    ))
    .bind(&p.id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let berkas: Vec<BerkasView> = brows
        .iter()
        .map(|r| BerkasView {
            id: crate::db::col_s(r, "id"),
            jenis: crate::db::col_s(r, "jenis"),
            nama_asli: crate::db::col_s(r, "nama_asli"),
            ukuran: col_i(r, "ukuran"),
        })
        .collect();
    let can_daftar_ulang = user.is_tu() && p.status == "Diterima";
    html_response(PpdbDetailTemplate {
        shell: shell_for(&st.db, &user, "Detail Pendaftar PPDB", flash_of(&params)).await,
        p,
        berkas,
        can_manage: can_manage(&user),
        can_daftar_ulang,
    })
}

pub async fn berkas_download(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_view_admin(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q("SELECT * FROM ppdb_berkas WHERE id = $1"))
        .bind(&id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let b = match rows.into_iter().next() {
        Some(r) => r,
        None => return err_response(StatusCode::NOT_FOUND, "Berkas tidak ditemukan."),
    };
    let stored = crate::db::col_s(&b, "nama_file");
    let mime = crate::db::col_s(&b, "mime");
    let path = std::path::Path::new(&st.upload_dir).join("ppdb").join(&stored);
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mut resp = Response::new(Body::from(bytes));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_str(if mime.is_empty() {
                    "application/octet-stream"
                } else {
                    &mime
                })
                .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
            );
            resp.into_response()
        }
        Err(_) => err_response(StatusCode::NOT_FOUND, "Berkas fisik tidak ditemukan."),
    }
}

async fn set_status(st: &AppState, user: &AuthUser, id: &str, status: &str, catatan: Option<String>, nilai: Option<String>) {
    let mut sql = "UPDATE ppdb_pendaftar SET status = $1, updated_at = $2".to_string();
    let mut binds: Vec<BV> = vec![BV::S(status.to_string()), BV::S(now_str())];
    if let Some(c) = catatan {
        binds.push(BV::O(Some(c)));
        sql += &format!(", catatan = ${}", binds.len());
    }
    if let Some(n) = nilai {
        binds.push(BV::O(Some(n)));
        sql += &format!(", nilai_seleksi = ${}", binds.len());
    }
    binds.push(BV::S(id.to_string()));
    sql += &format!(" WHERE id = ${}", binds.len());
    let _ = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .execute(&st.db.pool)
        .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ppdb_status", "ppdb_pendaftar", id, status).await;
}

pub async fn verifikasi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let p = match load_pendaftar(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pendaftar tidak ditemukan."),
    };
    if p.status != "Menunggu Verifikasi" {
        return super::redirect_to(&format!("/ppdb/{}?msg=Status+tidak+dapat+diverifikasi+lagi", p.id));
    }
    set_status(&st, &user, &p.id, "Terverifikasi", None, None).await;
    super::redirect_to(&format!("/ppdb/{}?msg=Berkas+terverifikasi", p.id))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TerimaForm {
    pub nilai_seleksi: String,
}

pub async fn terima(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<TerimaForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let p = match load_pendaftar(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pendaftar tidak ditemukan."),
    };
    if p.status != "Terverifikasi" {
        return super::redirect_to(&format!("/ppdb/{}?msg=Verifikasi+berkas+terlebih+dahulu", p.id));
    }
    // Cek kuota jalur terkait.
    let krows = sqlx::query(&st.db.q(
        "SELECT kuota FROM ppdb_kuota WHERE gelombang_id = $1 AND jurusan_id = $2 AND jalur = $3 LIMIT 1",
    ))
    .bind(&p.gelombang_id)
    .bind(&p.jurusan_id)
    .bind(&p.jalur)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if let Some(kr) = krows.into_iter().next() {
        let kuota = col_i(&kr, "kuota");
        let trows = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM ppdb_pendaftar WHERE gelombang_id = $1 AND jurusan_id = $2 AND jalur = $3 AND (status = 'Diterima' OR status = 'Daftar Ulang')",
        ))
        .bind(&p.gelombang_id)
        .bind(&p.jurusan_id)
        .bind(&p.jalur)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        let terisi = trows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
        if terisi >= kuota {
            return super::redirect_to(&format!("/ppdb/{}?msg=Kuota+jalur+ini+sudah+penuh", p.id));
        }
    }
    set_status(
        &st,
        &user,
        &p.id,
        "Diterima",
        None,
        non_empty(&f.nilai_seleksi),
    )
    .await;
    super::redirect_to(&format!("/ppdb/{}?msg=Pendaftar+dinyatakan+diterima", p.id))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TolakForm {
    pub catatan: String,
}

pub async fn tolak(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<TolakForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let p = match load_pendaftar(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pendaftar tidak ditemukan."),
    };
    set_status(&st, &user, &p.id, "Tidak Diterima", non_empty(&f.catatan), None).await;
    super::redirect_to(&format!("/ppdb/{}?msg=Pendaftar+dinyatakan+tidak+diterima", p.id))
}

pub async fn daftar_ulang(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !user.is_tu() {
        return forbidden();
    }
    let p = match load_pendaftar(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pendaftar tidak ditemukan."),
    };
    if p.status != "Diterima" {
        return super::redirect_to(&format!("/ppdb/{}?msg=Pendaftar+harus+berstatus+Diterima+terlebih+dahulu", p.id));
    }
    // Gelombang -> tahun ajaran tujuan -> rombel X jurusan tujuan.
    let grows = sqlx::query(&st.db.q(
        "SELECT tahun_ajaran_id FROM ppdb_gelombang WHERE id = $1",
    ))
    .bind(&p.gelombang_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let grow = match grows.into_iter().next() {
        Some(r) => r,
        None => return super::redirect_to(&format!("/ppdb/{}?msg=Gelombang+tidak+ditemukan", p.id)),
    };
    let ta_id = crate::db::col_s(&grow, "tahun_ajaran_id");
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
    let tahun_masuk: i64 = ta_nama
        .chars()
        .take(4)
        .collect::<String>()
        .parse::<i64>()
        .unwrap_or_else(|_| today_year());

    let rrows = sqlx::query(&st.db.q(
        "SELECT * FROM rombel WHERE tahun_ajaran_id = $1 AND jurusan_id = $2 AND tingkat = 10 ORDER BY nama LIMIT 1",
    ))
    .bind(&ta_id)
    .bind(&p.jurusan_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let rrow = match rrows.into_iter().next() {
        Some(r) => r,
        None => {
            return super::redirect_to(&format!(
                "/ppdb/{}?msg=Belum+ada+rombel+X+jurusan+tujuan+pada+tahun+ajaran+tujuan.+Buat+melalui+Master+Data.",
                p.id
            ))
        }
    };
    let rombel_id = crate::db::col_s(&rrow, "id");
    let wali_nama = crate::db::col_s(&rrow, "wali_nama");

    let nomor_induk = crate::handlers::siswa::generate_nomor_induk(
        &st,
        &user.sekolah_id,
        &p.jurusan_id,
        tahun_masuk,
    )
    .await;
    let sid = new_id();
    let today = crate::db::today_str();
    let binds: Vec<BV> = vec![
        BV::S(sid.clone()),
        BV::S(user.sekolah_id.clone()),
        BV::S(nomor_induk.clone()),
        BV::O(None),
        BV::O(non_empty(&p.nisn)),
        BV::S(p.nama.clone()),
        BV::O(non_empty(&p.tempat_lahir)),
        BV::O(non_empty(&p.tanggal_lahir)),
        BV::S(if p.jenis_kelamin.is_empty() { "L".to_string() } else { p.jenis_kelamin.clone() }),
        BV::O(non_empty(&p.agama)),
        BV::O(non_empty(&p.alamat)),
        BV::O(non_empty(&p.telepon)),
        BV::O(non_empty(&p.email)),
        BV::S("Baru".to_string()),
        BV::S(today.clone()),
        BV::I(tahun_masuk),
        BV::O(non_empty(&p.asal_sekolah)),
        BV::O(Some(rombel_id.clone())),
        BV::O(Some(p.jurusan_id.clone())),
        BV::I(10),
        BV::S("Aktif".to_string()),
        BV::S(now_str()),
        BV::S(now_str()),
    ];
    let res = sqlx::query(&st.db.q(
        "INSERT INTO siswa (id, sekolah_id, nomor_induk, nis, nisn, nama, tempat_lahir, tanggal_lahir, jenis_kelamin, agama, alamat, telepon, email, status_awal, tanggal_masuk, tahun_masuk, asal_sekolah, rombel_id, jurusan_id, tingkat, status, created_at, updated_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23)",
    ))
    .with_args(&binds)
    .execute(&st.db.pool)
    .await;
    if let Err(e) = res {
        eprintln!("Daftar ulang gagal: {:?}", e);
        return super::redirect_to(&format!("/ppdb/{}?msg=Gagal+membuat+buku+induk", p.id));
    }
    for (hubungan, nama) in [("Ayah", &p.nama_ayah), ("Ibu", &p.nama_ibu)] {
        if !nama.trim().is_empty() {
            let _ = sqlx::query(&st.db.q(
                "INSERT INTO orang_tua (id, siswa_id, hubungan, nama) VALUES ($1,$2,$3,$4)",
            ))
            .bind(new_id())
            .bind(&sid)
            .bind(hubungan)
            .bind(nama.trim())
            .execute(&st.db.pool)
            .await;
        }
    }
    if !p.asal_sekolah.trim().is_empty() {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO pendidikan_sebelumnya (id, siswa_id, jenjang, nama_sekolah) VALUES ($1,$2,$3,$4)",
        ))
        .bind(new_id())
        .bind(&sid)
        .bind("SMP/MTs")
        .bind(p.asal_sekolah.trim())
        .execute(&st.db.pool)
        .await;
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(new_id())
    .bind(&sid)
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .bind(&rombel_id)
    .bind(&p.jurusan_id)
    .bind(10)
    .bind(&wali_nama)
    .bind("Aktif")
    .bind("Penempatan awal (daftar ulang PPDB)")
    .bind(&today)
    .bind(Option::<String>::None)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE ppdb_pendaftar SET status = 'Daftar Ulang', siswa_id = $1, updated_at = $2 WHERE id = $3",
    ))
    .bind(&sid)
    .bind(now_str())
    .bind(&p.id)
    .execute(&st.db.pool)
    .await;
    // Tagihan daftar ulang dari jenis yang dikonfigurasi.
    let jrows = sqlx::query(&st.db.q(
        "SELECT id, nominal FROM jenis_tagihan WHERE sekolah_id = $1 AND konteks = 'daftar_ulang' AND aktif = 1 AND (tahun_ajaran_id IS NULL OR tahun_ajaran_id = $2)",
    ))
    .bind(&user.sekolah_id)
    .bind(&ta_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    for jr in &jrows {
        let _ = sqlx::query(&st.db.q(
            "INSERT INTO tagihan (id, sekolah_id, siswa_id, pendaftar_id, jenis_tagihan_id, tahun_ajaran_id, periode, nominal, terbit_dari, status, jatuh_tempo, created_by, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        ))
        .bind(new_id())
        .bind(&user.sekolah_id)
        .bind(&sid)
        .bind(Option::<String>::None)
        .bind(crate::db::col_s(jr, "id"))
        .bind(&ta_id)
        .bind(&ta_nama)
        .bind(col_i(jr, "nominal"))
        .bind("daftar_ulang")
        .bind("Belum Lunas")
        .bind(Option::<String>::None)
        .bind(&user.nama)
        .bind(now_str())
        .execute(&st.db.pool)
        .await;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "ppdb_daftar_ulang", "ppdb_pendaftar", &p.id, &format!("Buku induk {} dibuat: {}", p.nomor_daftar, nomor_induk)).await;
    super::notify_role(&st.db, &user.sekolah_id, "tu", "Daftar ulang PPDB", &format!("{} resmi menjadi siswa ({}) dan buku induknya dibuat.", p.nama, nomor_induk)).await;
    super::redirect_to(&format!(
        "/siswa/{}?msg=Daftar+ulang+PPDB+selesai.+Buku+Induk+{}+dibuat.",
        sid, nomor_induk.replace('/', "%2F")
    ))
}
