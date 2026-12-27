use super::{
    err_response, flash_of, html_response, load_sekolah, non_empty, parse_opt_i64, redirect_to,
    today_year, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::views::{
    shell_for, ImportBatchView, ImportPreviewTemplate, ImportRowView, ImportTemplate,
};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;

const TEMPLATE_HEADER: &str = "nomor_induk,nis,nisn,nama,tempat_lahir,tanggal_lahir,jenis_kelamin,agama,alamat,telepon,email,rombel_nama,tanggal_masuk,tahun_masuk,asal_sekolah,jenjang_asal,ayah_nama,ibu_nama";

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn can_import(user: &AuthUser) -> bool {
    user.is_tu() || user.is_operator()
}

#[derive(Clone)]
struct RombelInfo {
    id: String,
    jurusan_id: String,
    tingkat: i64,
    ta_id: String,
    wali_nama: String,
}

async fn load_rombel_map(st: &AppState, sekolah_id: &str) -> HashMap<String, RombelInfo> {
    let rows = sqlx::query(&st.db.q(
        "SELECT r.* FROM rombel r JOIN tahun_ajaran ta ON ta.id = r.tahun_ajaran_id \
         WHERE r.sekolah_id = $1 ORDER BY ta.aktif DESC, r.tingkat, r.nama",
    ))
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut map: HashMap<String, RombelInfo> = HashMap::new();
    for r in &rows {
        let nama = crate::db::col_s(r, "nama");
        let key = nama.trim().to_lowercase();
        map.entry(key).or_insert(RombelInfo {
            id: crate::db::col_s(r, "id"),
            jurusan_id: crate::db::col_s(r, "jurusan_id"),
            tingkat: col_i(r, "tingkat"),
            ta_id: crate::db::col_s(r, "tahun_ajaran_id"),
            wali_nama: crate::db::col_s(r, "wali_nama"),
        });
    }
    map
}

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_import(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM import_batches WHERE sekolah_id = $1 ORDER BY created_at DESC LIMIT 20",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let batches: Vec<ImportBatchView> = rows
        .iter()
        .map(|r| ImportBatchView {
            id: crate::db::col_s(r, "id"),
            nama_file: crate::db::col_s(r, "nama_file"),
            status: crate::db::col_s(r, "status"),
            total: col_i(r, "total_baris"),
            berhasil: col_i(r, "berhasil"),
            gagal: col_i(r, "gagal"),
            created_at: crate::db::col_s(r, "created_at"),
        })
        .collect();
    html_response(ImportTemplate {
        shell: shell_for(&st.db, &user, "Import / Export Data", flash_of(&params)).await,
        batches,
    })
}

pub async fn template_csv() -> Response {
    let body = format!(
        "{}\n2025/PPLG/099,10099,0011223344,Contoh Nama Siswa,Nusantara,2010-01-01,L,Islam,Jl. Contoh No. 1,081200000000,,X PPLG 1,2025-07-14,2025,SMP Negeri 1 Contoh,SMP/MTs,Ayah Contoh,Ibu Contoh\n",
        TEMPLATE_HEADER
    );
    let mut resp = Response::new(Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_static("attachment; filename=\"template-import.csv\""),
    );
    resp
}

// ---------- Parsing berkas ----------

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\r' => {}
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn cell_to_string(d: &calamine::Data) -> String {
    match d {
        calamine::Data::String(s) => s.trim().to_string(),
        calamine::Data::Float(f) => {
            if f.fract() == 0.0 && f.is_finite() {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        calamine::Data::Int(i) => i.to_string(),
        calamine::Data::Bool(b) => b.to_string(),
        calamine::Data::DateTime(dt) => {
            // ExcelDateTime: hari sejak 1899-12-30 (dengan bug hari kabisat Lotus).
            let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap();
            let d = base + chrono::Duration::days(dt.as_f64().floor() as i64);
            d.format("%Y-%m-%d").to_string()
        }
        calamine::Data::DateTimeIso(s) => s.chars().take(10).collect(),
        calamine::Data::DurationIso(s) => s.clone(),
        _ => String::new(),
    }
}

fn parse_xlsx(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    use calamine::Reader as _;
    let mut wb: calamine::Xlsx<std::io::Cursor<Vec<u8>>> =
        calamine::open_workbook_from_rs(std::io::Cursor::new(bytes.to_vec()))
            .map_err(|e| format!("Berkas Excel tidak valid: {}", e))?;
    let range = wb
        .worksheet_range_at(0)
        .ok_or_else(|| "Spreadsheet kosong".to_string())?
        .map_err(|e| format!("Gagal membaca lembar kerja: {}", e))?;
    Ok(range
        .rows()
        .map(|r| r.iter().map(cell_to_string).collect())
        .collect())
}

fn map_header(h: &str) -> Option<&'static str> {
    let n = h.trim().to_lowercase().replace(' ', "_");
    match n.as_str() {
        "nomor_induk" | "no_induk" => Some("nomor_induk"),
        "nis" => Some("nis"),
        "nisn" => Some("nisn"),
        "nama" | "nama_lengkap" | "nama_siswa" => Some("nama"),
        "tempat_lahir" => Some("tempat_lahir"),
        "tanggal_lahir" | "tgl_lahir" => Some("tanggal_lahir"),
        "jenis_kelamin" | "jk" | "gender" => Some("jenis_kelamin"),
        "agama" => Some("agama"),
        "alamat" => Some("alamat"),
        "telepon" | "telepon_hp" | "hp" | "no_hp" | "no_telepon" => Some("telepon"),
        "email" => Some("email"),
        "rombel_nama" | "rombel" | "kelas" | "nama_rombel" => Some("rombel_nama"),
        "tanggal_masuk" | "tgl_masuk" => Some("tanggal_masuk"),
        "tahun_masuk" | "angkatan" => Some("tahun_masuk"),
        "asal_sekolah" | "sekolah_asal" => Some("asal_sekolah"),
        "asal_alamat" => Some("asal_alamat"),
        "jenjang_asal" | "jenjang" => Some("jenjang_asal"),
        "ayah_nama" | "nama_ayah" => Some("ayah_nama"),
        "ibu_nama" | "nama_ibu" => Some("ibu_nama"),
        _ => None,
    }
}

fn normalize_jk(s: &str) -> String {
    let t = s.trim().to_uppercase();
    if t.starts_with('P') && !t.starts_with("PRIA") {
        "P".to_string()
    } else if t.is_empty() {
        "L".to_string()
    } else {
        "L".to_string()
    }
}

// ---------- Pratinjau (dry-run) ----------

pub async fn preview_upload(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    mut multipart: Multipart,
) -> Response {
    if !can_import(&user) {
        return forbidden();
    }
    let mut file: Option<(String, Vec<u8>)> = None;
    while let Some(field) = multipart.next_field().await.ok().flatten() {
        if field.name() == Some("file") {
            let filename = field.file_name().unwrap_or("berkas").to_string();
            match field.bytes().await {
                Ok(bytes) => {
                    if bytes.len() > 10 * 1024 * 1024 {
                        return redirect_to("/import?msg=Ukuran+berkas+melebihi+10+MB");
                    }
                    file = Some((filename, bytes.to_vec()));
                }
                Err(_) => return redirect_to("/import?msg=Gagal+membaca+berkas"),
            }
        }
    }
    let (filename, bytes) = match file {
        Some(v) => v,
        None => return redirect_to("/import?msg=Pilih+berkas+CSV/Excel+terlebih+dahulu"),
    };
    let lower = filename.to_lowercase();
    let table: Vec<Vec<String>> = if lower.ends_with(".xlsx") {
        match parse_xlsx(&bytes) {
            Ok(t) => t,
            Err(e) => {
                return redirect_to(&format!(
                    "/import?msg={}",
                    e.replace(' ', "+").replace(':', "%3A")
                ))
            }
        }
    } else if lower.ends_with(".csv") || lower.ends_with(".txt") {
        parse_csv(&String::from_utf8_lossy(&bytes))
    } else {
        return redirect_to("/import?msg=Format+hanya+.csv+atau+.xlsx");
    };
    if table.is_empty() {
        return redirect_to("/import?msg=Berkas+kosong+atau+tidak+terbaca");
    }
    let header_idx: HashMap<String, usize> = table[0]
        .iter()
        .enumerate()
        .filter_map(|(i, h)| map_header(h).map(|k| (k.to_string(), i)))
        .collect();
    if !header_idx.contains_key("nama") || !header_idx.contains_key("rombel_nama") {
        return redirect_to(
            "/import?msg=Header+wajib+mencakup+kolom+nama+dan+rombel_nama+(unduh+template)",
        );
    }
    let get = |row: &[String], key: &str| -> String {
        header_idx
            .get(key)
            .and_then(|i| row.get(*i))
            .cloned()
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    let rombel_map = load_rombel_map(&st, &user.sekolah_id).await;
    let nisn_rows = sqlx::query(&st.db.q(
        "SELECT nisn FROM siswa WHERE sekolah_id = $1 AND nisn IS NOT NULL",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let existing_nisn: HashSet<String> = nisn_rows
        .iter()
        .map(|r| crate::db::col_s(r, "nisn"))
        .collect();

    let mut errors: Vec<String> = Vec::new();
    let mut valid_json: Vec<serde_json::Value> = Vec::new();
    let mut preview_rows: Vec<ImportRowView> = Vec::new();
    let mut total = 0i64;

    for (idx, row) in table.iter().enumerate().skip(1) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        total += 1;
        let line_no = idx + 1;
        let nama = get(row, "nama");
        let nisn = get(row, "nisn");
        let rombel_nama = get(row, "rombel_nama");
        let mut row_errors: Vec<String> = Vec::new();
        if nama.is_empty() {
            row_errors.push("nama kosong".into());
        }
        if !nisn.is_empty() && !crate::models::valid_nisn(&nisn) {
            row_errors.push("NISN harus 10 digit".into());
        }
        for f in ["tanggal_lahir", "tanggal_masuk"] {
            let v = get(row, f);
            if !crate::models::valid_tanggal(&v) {
                row_errors.push(format!("format {} harus YYYY-MM-DD", f));
            }
        }
        let rinfo = rombel_map.get(&rombel_nama.trim().to_lowercase());
        if rinfo.is_none() {
            row_errors.push(format!("rombel '{}' tidak ditemukan", rombel_nama));
        }
        if !row_errors.is_empty() {
            errors.push(format!("Baris {}: {}", line_no, row_errors.join("; ")));
            continue;
        }
        let rinfo = rinfo.expect("sudah divalidasi ada");
        let aksi = if !nisn.is_empty() && existing_nisn.contains(&nisn) {
            "Update (NISN sudah ada)"
        } else {
            "Baru"
        };
        preview_rows.push(ImportRowView {
            nama: nama.clone(),
            nisn: nisn.clone(),
            rombel_label: rombel_nama.clone(),
            aksi: aksi.to_string(),
        });
        valid_json.push(serde_json::json!({
            "nomor_induk": get(row, "nomor_induk"),
            "nis": get(row, "nis"),
            "nisn": nisn,
            "nama": nama,
            "tempat_lahir": get(row, "tempat_lahir"),
            "tanggal_lahir": get(row, "tanggal_lahir"),
            "jenis_kelamin": normalize_jk(&get(row, "jenis_kelamin")),
            "agama": get(row, "agama"),
            "alamat": get(row, "alamat"),
            "telepon": get(row, "telepon"),
            "email": get(row, "email"),
            "rombel_id": rinfo.id,
            "rombel_nama": rombel_nama,
            "jurusan_id": rinfo.jurusan_id,
            "tingkat": rinfo.tingkat,
            "ta_id": rinfo.ta_id,
            "wali_nama": rinfo.wali_nama,
            "tanggal_masuk": get(row, "tanggal_masuk"),
            "tahun_masuk": get(row, "tahun_masuk"),
            "asal_sekolah": get(row, "asal_sekolah"),
            "asal_alamat": get(row, "asal_alamat"),
            "jenjang_asal": get(row, "jenjang_asal"),
            "ayah_nama": get(row, "ayah_nama"),
            "ibu_nama": get(row, "ibu_nama"),
        }));
    }

    let batch_id = new_id();
    let payload = serde_json::json!({ "rows": valid_json, "errors": errors }).to_string();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO import_batches (id, sekolah_id, nama_file, total_baris, berhasil, gagal, status, payload, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    ))
    .bind(&batch_id)
    .bind(&user.sekolah_id)
    .bind(&filename)
    .bind(total)
    .bind(0)
    .bind(errors.len() as i64)
    .bind("pratinjau")
    .bind(payload)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;

    html_response(ImportPreviewTemplate {
        shell: shell_for(&st.db, &user, "Pratinjau Import", None).await,
        batch_id,
        nama_file: filename,
        valid_count: preview_rows.len() as i64,
        errors,
        rows: preview_rows,
    })
}

// ---------- Konfirmasi import ----------

fn jget(obj: &serde_json::Value, key: &str) -> String {
    obj.get(key).and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
}

async fn execute_import_row(
    st: &AppState,
    user: &AuthUser,
    obj: &serde_json::Value,
    rombel_by_id: &HashMap<String, RombelInfo>,
) -> Result<(), String> {
    let rombel_id = jget(obj, "rombel_id");
    let rinfo = rombel_by_id
        .get(&rombel_id)
        .ok_or_else(|| "Rombel tidak ditemukan".to_string())?;
    let nisn = jget(obj, "nisn");
    let nama = jget(obj, "nama");
    if nama.is_empty() {
        return Err("Nama kosong".to_string());
    }

    // Sinkronisasi: NISN yang sudah ada -> update, tidak membuat nomor induk baru.
    if !nisn.is_empty() {
        let rows = sqlx::query(&st.db.q(
            "SELECT id FROM siswa WHERE sekolah_id = $1 AND nisn = $2 LIMIT 1",
        ))
        .bind(&user.sekolah_id)
        .bind(&nisn)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if let Some(r) = rows.into_iter().next() {
            let sid = crate::db::col_s(&r, "id");
            let binds: Vec<BV> = vec![
                BV::O(non_empty(&jget(obj, "nis"))),
                BV::S(nama.clone()),
                BV::O(non_empty(&jget(obj, "tempat_lahir"))),
                BV::O(non_empty(&jget(obj, "tanggal_lahir"))),
                BV::S(jget(obj, "jenis_kelamin")),
                BV::O(non_empty(&jget(obj, "agama"))),
                BV::O(non_empty(&jget(obj, "alamat"))),
                BV::O(non_empty(&jget(obj, "telepon"))),
                BV::O(non_empty(&jget(obj, "email"))),
                BV::O(Some(rombel_id.clone())),
                BV::O(Some(rinfo.jurusan_id.clone())),
                BV::I(rinfo.tingkat),
                BV::S(now_str()),
                BV::S(sid),
                BV::S(user.sekolah_id.clone()),
            ];
            let _ = sqlx::query(&st.db.q(
                "UPDATE siswa SET nis=$1, nama=$2, tempat_lahir=$3, tanggal_lahir=$4, jenis_kelamin=$5, agama=$6, alamat=$7, telepon=$8, email=$9, rombel_id=$10, jurusan_id=$11, tingkat=$12, updated_at=$13 WHERE id=$14 AND sekolah_id=$15",
            ))
            .with_args(&binds)
            .execute(&st.db.pool)
            .await;
            return Ok(());
        }
    }

    let tahun_masuk = parse_opt_i64(&jget(obj, "tahun_masuk")).unwrap_or_else(today_year);
    let nomor_given = jget(obj, "nomor_induk");
    let nomor_induk = if nomor_given.is_empty() {
        crate::handlers::siswa::generate_nomor_induk(
            st,
            &user.sekolah_id,
            &rinfo.jurusan_id,
            tahun_masuk,
        )
        .await
    } else {
        nomor_given
    };
    let dup = sqlx::query(&st.db.q(
        "SELECT COUNT(*) AS c FROM siswa WHERE sekolah_id = $1 AND nomor_induk = $2",
    ))
    .bind(&user.sekolah_id)
    .bind(&nomor_induk)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    if dup.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) > 0 {
        return Err(format!("Nomor induk {} sudah dipakai", nomor_induk));
    }
    let tanggal_masuk = {
        let t = jget(obj, "tanggal_masuk");
        if t.is_empty() { crate::db::today_str() } else { t }
    };
    let sid = new_id();
    let binds: Vec<BV> = vec![
        BV::S(sid.clone()),
        BV::S(user.sekolah_id.clone()),
        BV::S(nomor_induk.clone()),
        BV::O(non_empty(&jget(obj, "nis"))),
        BV::O(non_empty(&nisn)),
        BV::S(nama.clone()),
        BV::O(non_empty(&jget(obj, "tempat_lahir"))),
        BV::O(non_empty(&jget(obj, "tanggal_lahir"))),
        BV::S(jget(obj, "jenis_kelamin")),
        BV::O(non_empty(&jget(obj, "agama"))),
        BV::O(non_empty(&jget(obj, "alamat"))),
        BV::O(non_empty(&jget(obj, "telepon"))),
        BV::O(non_empty(&jget(obj, "email"))),
        BV::S("Baru".to_string()),
        BV::S(tanggal_masuk.clone()),
        BV::I(tahun_masuk),
        BV::O(non_empty(&jget(obj, "asal_sekolah"))),
        BV::O(Some(rombel_id.clone())),
        BV::O(Some(rinfo.jurusan_id.clone())),
        BV::I(rinfo.tingkat),
        BV::S("Aktif".to_string()),
        BV::S(now_str()),
        BV::S(now_str()),
    ];
    let args_result = sqlx::query(&st.db.q(
        "INSERT INTO siswa (id, sekolah_id, nomor_induk, nis, nisn, nama, tempat_lahir, tanggal_lahir, jenis_kelamin, agama, alamat, telepon, email, status_awal, tanggal_masuk, tahun_masuk, asal_sekolah, rombel_id, jurusan_id, tingkat, status, created_at, updated_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23)",
    ))
    .with_args(&binds)
    .execute(&st.db.pool)
    .await;
    if let Err(e) = args_result {
        return Err(format!("Gagal menyimpan: {}", e));
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(new_id())
    .bind(&sid)
    .bind(&user.sekolah_id)
    .bind(&rinfo.ta_id)
    .bind(&rombel_id)
    .bind(&rinfo.jurusan_id)
    .bind(rinfo.tingkat)
    .bind(&rinfo.wali_nama)
    .bind("Aktif")
    .bind("Penempatan awal (import)")
    .bind(&tanggal_masuk)
    .bind(Option::<String>::None)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    for (hubungan, nama_field) in [("Ayah", "ayah_nama"), ("Ibu", "ibu_nama")] {
        let onama = jget(obj, nama_field);
        if !onama.is_empty() {
            let _ = sqlx::query(&st.db.q(
                "INSERT INTO orang_tua (id, siswa_id, hubungan, nama) VALUES ($1,$2,$3,$4)",
            ))
            .bind(new_id())
            .bind(&sid)
            .bind(hubungan)
            .bind(&onama)
            .execute(&st.db.pool)
            .await;
        }
    }
    Ok(())
}

pub async fn confirm_import(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_import(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM import_batches WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let batch = match rows.into_iter().next() {
        Some(r) => r,
        None => return err_response(StatusCode::NOT_FOUND, "Batch import tidak ditemukan."),
    };
    if crate::db::col_s(&batch, "status") != "pratinjau" {
        return redirect_to("/import?msg=Batch+ini+sudah+diproses");
    }
    let payload_str = crate::db::col_s(&batch, "payload");
    let payload: serde_json::Value = serde_json::from_str(&payload_str)
        .unwrap_or_else(|_| serde_json::json!({"rows": []}));
    let items = payload
        .get("rows")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    // Peta rombel berdasarkan id untuk eksekusi.
    let rmap = load_rombel_map(&st, &user.sekolah_id).await;
    let mut by_id: HashMap<String, RombelInfo> = HashMap::new();
    for info in rmap.values() {
        by_id.insert(info.id.clone(), info.clone());
    }

    let mut berhasil = 0i64;
    let mut gagal_errors: Vec<String> = Vec::new();
    for obj in &items {
        match execute_import_row(&st, &user, obj, &by_id).await {
            Ok(()) => berhasil += 1,
            Err(e) => gagal_errors.push(format!(
                "{}: {}",
                jget(obj, "nama"),
                e
            )),
        }
    }
    let gagal = gagal_errors.len() as i64;
    let new_payload = serde_json::json!({
        "rows": items,
        "errors": payload.get("errors").cloned().unwrap_or(serde_json::json!([])),
        "execution_errors": gagal_errors,
    })
    .to_string();
    let _ = sqlx::query(&st.db.q(
        "UPDATE import_batches SET status = 'selesai', berhasil = $1, gagal = $2, payload = $3 WHERE id = $4",
    ))
    .bind(berhasil)
    .bind(gagal)
    .bind(new_payload)
    .bind(&id)
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "import_selesai", "import", &id, &format!("Import selesai: berhasil {}, gagal {}", berhasil, gagal)).await;
    super::notify(&st.db, &user.sekolah_id, &user.user_id, "Import selesai", &format!("Import data selesai. Berhasil {} baris, gagal {} baris.", berhasil, gagal)).await;
    super::notify_role(&st.db, &user.sekolah_id, "tu", "Import data selesai", &format!("Import {} selesai: berhasil {}, gagal {}.", crate::db::col_s(&batch, "nama_file"), berhasil, gagal)).await;
    redirect_to(&format!(
        "/import?msg=Import+selesai.+Berhasil+{}+baris,+gagal+{}+baris.",
        berhasil, gagal
    ))
}

// ---------- Export ----------

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub async fn export_csv(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !(user.is_tu() || user.is_operator() || user.is_kepsek()) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE s.sekolah_id = $1 ORDER BY s.tahun_masuk, s.tingkat, s.nama LIMIT 5000",
        crate::models::SISWA_SELECT
    )))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let mut out = String::from(TEMPLATE_HEADER);
    out.push('\n');
    for r in &rows {
        let s = crate::models::Siswa::from_row(r);
        let fields: Vec<String> = vec![
            s.nomor_induk,
            s.nis,
            s.nisn,
            s.nama,
            s.tempat_lahir,
            s.tanggal_lahir,
            s.jenis_kelamin,
            s.agama,
            s.alamat,
            s.telepon,
            s.email,
            s.rombel_nama,
            s.tanggal_masuk,
            s.tahun_masuk.to_string(),
            s.asal_sekolah,
            String::new(),
            String::new(),
            String::new(),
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
    let mut resp = Response::new(Body::from(out));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_static("attachment; filename=\"export-buku-induk.csv\""),
    );
    resp
}

fn sanitize_filename(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "siswa".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub async fn export_zip(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !(user.is_tu() || user.is_kepsek()) {
        return forbidden();
    }
    let tahun: i64 = params
        .get("tahun")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(today_year);
    let binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone()), BV::I(tahun)];
    let sql = format!(
        "{} WHERE s.sekolah_id = $1 AND s.tahun_masuk = $2 ORDER BY j.nama, s.tingkat, s.nama LIMIT 500",
        crate::models::SISWA_SELECT
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    if rows.is_empty() {
        return err_response(
            StatusCode::NOT_FOUND,
            &format!("Tidak ada siswa untuk angkatan {}.", tahun),
        );
    }
    let sekolah = load_sekolah(&st.db, &user.sekolah_id).await;
    let cursor = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(cursor);
    for r in &rows {
        let s = crate::models::Siswa::from_row(r);
        let bundle = super::bundle_of(&st.db, &s, &user).await;
        let template = crate::views::CetakTemplate {
            sekolah: sekolah.clone(),
            bundles: vec![bundle],
            tanggal_cetak: crate::db::today_str(),
        };
        let html = match askama::Template::render(&template) {
            Ok(h) => h,
            Err(_) => continue,
        };
        let fname = format!(
            "{}-{}.html",
            sanitize_filename(&s.nomor_induk),
            sanitize_filename(&s.nama)
        );
        let options: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default();
        if writer.start_file(fname.as_str(), options).is_err() {
            continue;
        }
        let _ = writer.write_all(html.as_bytes());
    }
    let cursor = match writer.finish() {
        Ok(c) => c,
        Err(_) => {
            return err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Gagal membuat arsip ZIP massal.",
            )
        }
    };
    let mut resp = Response::new(Body::from(cursor.into_inner()));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/zip"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&format!(
            "attachment; filename=\"buku-induk-{}.zip\"",
            tahun
        ))
        .unwrap_or_else(|_| header::HeaderValue::from_static("attachment")),
    );
    resp.into_response()
}

use askama::Template as _AskamaRender;
