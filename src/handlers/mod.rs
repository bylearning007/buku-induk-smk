pub mod absensi;
pub mod api;
pub mod backup;
pub mod guru;
pub mod import_data;
pub mod industri;
pub mod jadwal;
pub mod keuangan;
pub mod ppdb;
pub mod kurikulum;
pub mod master;
pub mod notifikasi;
pub mod pages;
pub mod pengguna;
pub mod persetujuan;
pub mod portal;
pub mod rapor;
pub mod siswa;
pub mod tfa;
pub mod wali_bk;

use crate::auth::AuthUser;
use crate::db::Db;
use crate::models::{
    Dokumen, KelasHistory, Kelulusan, Mutasi, OrangTua, Pelanggaran, Pendidikan, Pkl, Prestasi,
    Sekolah, Siswa, Ukk, SISWA_SELECT,
};
use crate::views::{
    status_class, CetakBundle, ErrorTemplate, OrangTuaView, PendidikanView, SiswaDetailView,
};
use askama::Template;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};

pub fn html_response<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(s) => Html(s).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Terjadi kesalahan tampilan: {e}"),
        )
            .into_response(),
    }
}

pub fn err_response(status: StatusCode, msg: &str) -> Response {
    let t = ErrorTemplate {
        kode: status.as_u16().to_string(),
        pesan: msg.to_string(),
    };
    let body = t.render().unwrap_or_else(|_| msg.to_string());
    (status, Html(body)).into_response()
}

pub fn redirect_to(path: &str) -> Response {
    Redirect::to(path).into_response()
}

pub fn url_decode_minimal(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn flash_of(params: &std::collections::HashMap<String, String>) -> Option<String> {
    params.get("msg").map(|m| url_decode_minimal(m))
}

pub fn err_of(params: &std::collections::HashMap<String, String>) -> Option<String> {
    params.get("err").map(|m| url_decode_minimal(m))
}

// --- Bind values dinamis untuk query dengan filter opsional ---

pub enum BV {
    S(String),
    O(Option<String>),
    I(i64),
    N(Option<i64>),
}

/// Mengikat daftar BV ke sebuah sqlx Query secara berurutan ($1, $2, ... / ?).
pub trait BindAll<'q> {
    fn with_args(self, binds: &[BV]) -> Self;
}

impl<'q> BindAll<'q>
    for sqlx::query::Query<'q, sqlx::any::Any, sqlx::any::AnyArguments<'q>>
{
    fn with_args(mut self, binds: &[BV]) -> Self {
        for b in binds {
            self = match b {
                BV::S(s) => self.bind(s.clone()),
                BV::O(o) => self.bind(o.clone()),
                BV::I(i) => self.bind(*i),
                BV::N(o) => self.bind(*o),
            };
        }
        self
    }
}

// --- Notifikasi in-app (Fase 2) ---

pub async fn notify(db: &Db, sekolah_id: &str, user_id: &str, judul: &str, pesan: &str) {
    let _ = sqlx::query(&db.q(
        "INSERT INTO notifications (id, sekolah_id, user_id, judul, pesan, dibaca, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    ))
    .bind(crate::db::new_id())
    .bind(sekolah_id)
    .bind(user_id)
    .bind(judul)
    .bind(pesan)
    .bind(0)
    .bind(crate::db::now_str())
    .execute(&db.pool)
    .await;
    // Email opsional: hanya bila SMTP_HOST dikonfigurasi (relay LAN tanpa TLS/auth).
    if std::env::var("SMTP_HOST").is_ok() {
        let rows = sqlx::query(&db.q("SELECT email FROM users WHERE id = $1"))
            .bind(user_id)
            .fetch_all(&db.pool)
            .await
            .unwrap_or_default();
        if let Some(email) = rows
            .into_iter()
            .next()
            .and_then(|r| crate::db::col_so(&r, "email"))
        {
            dispatch_email(email, judul.to_string(), pesan.to_string());
        }
    }
}

fn smtp_send_sync(hostport: &str, from: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    let clean = |s: &str| s.replace(['\r', '\n'], " ");
    let mut stream = std::net::TcpStream::connect(hostport)
        .map_err(|e| format!("connect smtp: {}", e))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .ok();
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|e| format!("clone smtp stream: {}", e))?,
    );
    fn smtp_read(reader: &mut BufReader<std::net::TcpStream>) -> Result<String, String> {
        use std::io::BufRead;
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("baca smtp: {}", e))?;
        Ok(line)
    }
    fn smtp_cmd(
        stream: &mut std::net::TcpStream,
        reader: &mut BufReader<std::net::TcpStream>,
        line: &str,
    ) -> Result<String, String> {
        use std::io::Write;
        stream
            .write_all(format!("{}\r\n", line).as_bytes())
            .map_err(|e| format!("tulis smtp: {}", e))?;
        smtp_read(reader)
    }
    let _ = smtp_read(&mut reader)?;
    smtp_cmd(&mut stream, &mut reader, "EHLO buku-induk-smk")?;
    smtp_cmd(&mut stream, &mut reader, &format!("MAIL FROM:<{}>", clean(from)))?;
    smtp_cmd(&mut stream, &mut reader, &format!("RCPT TO:<{}>", clean(to)))?;
    smtp_cmd(&mut stream, &mut reader, "DATA")?;
    let msg = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\n\r\n{}\r\n.\r\n",
        clean(from),
        clean(to),
        clean(subject),
        body
    );
    stream
        .write_all(msg.as_bytes())
        .map_err(|e| format!("tulis data smtp: {}", e))?;
    let _ = smtp_read(&mut reader)?;
    let _ = smtp_cmd(&mut stream, &mut reader, "QUIT");
    Ok(())
}

pub fn dispatch_email(to: String, subject: String, body: String) {
    let host = match std::env::var("SMTP_HOST") {
        Ok(h) if !h.trim().is_empty() => h.trim().to_string(),
        _ => return,
    };
    let from = std::env::var("SMTP_FROM")
        .unwrap_or_else(|_| "bukuinduk@sekolah.local".to_string());
    tokio::task::spawn_blocking(move || {
        let _ = smtp_send_sync(&host, &from, &to, &subject, &body);
    });
}

pub async fn notify_role(db: &Db, sekolah_id: &str, role: &str, judul: &str, pesan: &str) {
    let rows = sqlx::query(&db.q(
        "SELECT id FROM users WHERE sekolah_id = $1 AND role = $2 AND aktif = 1",
    ))
    .bind(sekolah_id)
    .bind(role)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    for r in &rows {
        notify(db, sekolah_id, &crate::db::col_s(r, "id"), judul, pesan).await;
    }
}

// --- Loader ---

pub async fn load_siswa(db: &Db, sekolah_id: &str, id: &str) -> Option<Siswa> {
    let rows = sqlx::query(&db.q(&format!(
        "{} WHERE s.id = $1 AND s.sekolah_id = $2",
        SISWA_SELECT
    )))
    .bind(id)
    .bind(sekolah_id)
    .fetch_all(&db.pool)
    .await
    .ok()?;
    rows.into_iter().next().map(|r| Siswa::from_row(&r))
}

pub async fn load_sekolah(db: &Db, sekolah_id: &str) -> Sekolah {
    let rows = sqlx::query(&db.q("SELECT * FROM sekolah WHERE id = $1"))
        .bind(sekolah_id)
        .fetch_all(&db.pool)
        .await
        .unwrap_or_default();
    if let Some(r) = rows.into_iter().next() {
        Sekolah {
            id: crate::db::col_s(&r, "id"),
            nama: crate::db::col_s(&r, "nama"),
            npsn: crate::db::col_s(&r, "npsn"),
            alamat: crate::db::col_s(&r, "alamat"),
            kepala_nama: crate::db::col_s(&r, "kepala_nama"),
            kepala_nip: crate::db::col_s(&r, "kepala_nip"),
        }
    } else {
        Sekolah {
            id: sekolah_id.to_string(),
            nama: "SMK".to_string(),
            npsn: String::new(),
            alamat: String::new(),
            kepala_nama: String::new(),
            kepala_nip: String::new(),
        }
    }
}

// --- Hak akses per siswa ---

pub fn can_view_siswa(user: &AuthUser, s: &Siswa) -> bool {
    if user.is_wali() {
        user.rombel_id.as_deref() == Some(s.rombel_id.as_str())
    } else {
        true
    }
}

pub fn can_catatan(user: &AuthUser, s: &Siswa) -> bool {
    !s.locked()
        && (user.is_tu()
            || user.is_bk()
            || (user.is_wali() && user.rombel_id.as_deref() == Some(s.rombel_id.as_str())))
}

pub fn can_mutasi(user: &AuthUser, s: &Siswa) -> bool {
    !s.locked() && (user.is_tu() || user.is_wakasis())
}

pub fn can_kelulusan(user: &AuthUser, s: &Siswa) -> bool {
    !s.locked() && user.is_tu()
}

pub fn can_dokumen(user: &AuthUser, s: &Siswa) -> bool {
    !s.locked() && (user.is_tu() || user.is_operator())
}

pub fn detail_view(s: &Siswa, user: &AuthUser) -> SiswaDetailView {
    let wali_own =
        user.is_wali() && user.rombel_id.as_deref() == Some(s.rombel_id.as_str());
    SiswaDetailView {
        id: s.id.clone(),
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
        tinggi_badan: s.tinggi_badan.map(|v| v.to_string()).unwrap_or_default(),
        berat_badan: s.berat_badan.map(|v| v.to_string()).unwrap_or_default(),
        keterangan_kesehatan: s.keterangan_kesehatan.clone(),
        bahasa_rumah: s.bahasa_rumah.clone(),
        anak_ke: s.anak_ke.map(|v| v.to_string()).unwrap_or_default(),
        jumlah_saudara: s.jumlah_saudara.map(|v| v.to_string()).unwrap_or_default(),
        status_awal: s.status_awal.clone(),
        tanggal_masuk: s.tanggal_masuk.clone(),
        asal_sekolah: s.asal_sekolah.clone(),
        asal_alamat: s.asal_alamat.clone(),
        tahun_lulus_asal: s.tahun_lulus_asal.map(|v| v.to_string()).unwrap_or_default(),
        ijazah_asal_nomor: s.ijazah_asal_nomor.clone(),
        jurusan_nama: s.jurusan_nama.clone(),
        rombel_nama: s.rombel_nama.clone(),
        tingkat_label: s.tingkat_label(),
        status: s.status.clone(),
        status_class: status_class(&s.status),
        locked: s.locked(),
        can_edit: user.is_tu() && !s.locked(),
        can_unlock: user.can_unlock() && s.locked(),
        can_catatan: can_catatan(user, s),
        can_mutasi: can_mutasi(user, s),
        can_kelulusan: can_kelulusan(user, s),
        can_dokumen: can_dokumen(user, s),
        can_cetak: true,
        can_view_wali_notes: user.is_tu() || user.is_kepsek() || user.is_wakasis() || wali_own,
        can_write_wali: !s.locked() && (user.is_tu() || wali_own),
        can_bk_notes: user.is_bk() || user.is_kepsek(),
        can_bk_write: user.is_bk(),
        can_request_unlock: user.is_tu() && s.locked(),
        can_input_nilai: user.is_tu() || user.role == "guru" || user.is_wali(),
        can_keuangan_full: user.is_tu() || user.role == "bendahara" || user.is_kepsek(),
        can_keuangan_flag: user.is_wakasis() || wali_own,
    }
}

// --- Relasi per siswa ---

pub async fn orang_tua_of(db: &Db, siswa_id: &str) -> Vec<OrangTua> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM orang_tua WHERE siswa_id = $1 ORDER BY hubungan",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(OrangTua::from_row).collect()
}

pub fn orang_tua_views(list: Vec<OrangTua>, user: &AuthUser) -> Vec<OrangTuaView> {
    let full = user.is_tu() || user.is_kepsek();
    list.iter()
        .map(|o| {
            let mut v = OrangTuaView::from(o);
            if !full {
                v.nik_display = crate::views::mask_nik(&o.nik);
            }
            v
        })
        .collect()
}

pub async fn pendidikan_of(db: &Db, siswa_id: &str) -> Vec<Pendidikan> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM pendidikan_sebelumnya WHERE siswa_id = $1 ORDER BY tahun_lulus",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Pendidikan::from_row).collect()
}

pub async fn riwayat_of(db: &Db, siswa_id: &str) -> Vec<KelasHistory> {
    let rows = sqlx::query(&db.q(
        "SELECT h.*, ta.nama AS tahun_ajaran_nama, r.nama AS rombel_nama, j.nama AS jurusan_nama \
         FROM siswa_kelas_history h \
         LEFT JOIN tahun_ajaran ta ON ta.id = h.tahun_ajaran_id \
         LEFT JOIN rombel r ON r.id = h.rombel_id \
         LEFT JOIN jurusan j ON j.id = h.jurusan_id \
         WHERE h.siswa_id = $1 ORDER BY h.berlaku_dari, h.created_at",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(KelasHistory::from_row).collect()
}

pub async fn prestasi_of(db: &Db, siswa_id: &str) -> Vec<Prestasi> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM prestasi WHERE siswa_id = $1 ORDER BY tanggal DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Prestasi::from_row).collect()
}

pub async fn pelanggaran_of(db: &Db, siswa_id: &str) -> Vec<Pelanggaran> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM pelanggaran WHERE siswa_id = $1 ORDER BY tanggal DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Pelanggaran::from_row).collect()
}

pub async fn pkl_of(db: &Db, siswa_id: &str) -> Vec<Pkl> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM pkl WHERE siswa_id = $1 ORDER BY mulai DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Pkl::from_row).collect()
}

pub async fn ukk_of(db: &Db, siswa_id: &str) -> Vec<Ukk> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM ukk WHERE siswa_id = $1 ORDER BY tanggal DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Ukk::from_row).collect()
}

pub async fn mutasi_of(db: &Db, siswa_id: &str) -> Vec<Mutasi> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM mutasi WHERE siswa_id = $1 ORDER BY tanggal DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Mutasi::from_row).collect()
}

pub async fn kelulusan_of(db: &Db, siswa_id: &str) -> Option<Kelulusan> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM kelulusan WHERE siswa_id = $1 ORDER BY tahun DESC LIMIT 1",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| Kelulusan::from_row(&r))
}

pub async fn dokumen_of(db: &Db, siswa_id: &str) -> Vec<Dokumen> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM dokumen WHERE siswa_id = $1 ORDER BY created_at DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(Dokumen::from_row).collect()
}

pub async fn catatan_wali_of(
    db: &Db,
    siswa_id: &str,
) -> Vec<crate::models::CatatanWali> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM catatan_wali WHERE siswa_id = $1 ORDER BY tanggal DESC, created_at DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(crate::models::CatatanWali::from_row).collect()
}

pub async fn catatan_bk_of(db: &Db, siswa_id: &str) -> Vec<crate::models::CatatanBk> {
    let rows = sqlx::query(&db.q(
        "SELECT * FROM catatan_bk WHERE siswa_id = $1 ORDER BY tanggal DESC, created_at DESC",
    ))
    .bind(siswa_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.iter().map(crate::models::CatatanBk::from_row).collect()
}

pub async fn bundle_of(db: &Db, s: &Siswa, user: &AuthUser) -> CetakBundle {
    CetakBundle {
        siswa: detail_view(s, user),
        orang_tua: orang_tua_views(orang_tua_of(db, &s.id).await, user),
        pendidikan: pendidikan_of(db, &s.id)
            .await
            .iter()
            .map(PendidikanView::from)
            .collect(),
        riwayat: riwayat_of(db, &s.id).await,
        prestasi: prestasi_of(db, &s.id).await,
        pelanggaran: pelanggaran_of(db, &s.id).await,
        pkl: pkl_of(db, &s.id).await,
        ukk: ukk_of(db, &s.id).await,
        mutasi: mutasi_of(db, &s.id).await,
        kelulusan: kelulusan_of(db, &s.id).await,
    }
}

// --- Util kecil ---

pub fn parse_opt_i64(s: &str) -> Option<i64> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        t.parse::<i64>().ok()
    }
}

pub fn format_rupiah(n: i64) -> String {
    let neg = n < 0;
    let mut digits = n.unsigned_abs().to_string();
    let mut grouped = String::new();
    while digits.len() > 3 {
        let split = digits.len() - 3;
        grouped = format!(".{}{}", &digits[split..], grouped);
        digits.truncate(split);
    }
    format!("{}Rp{}{}", if neg { "-" } else { "" }, digits, grouped)
}

pub fn today_year() -> i64 {
    chrono::Utc::now()
        .format("%Y")
        .to_string()
        .parse::<i64>()
        .unwrap_or(2025)
}

// --- Pembantu Fase 3: tahun ajaran, semester, kunci rapor, penugasan ---

pub async fn ta_aktif(db: &Db, sekolah_id: &str) -> Option<(String, String)> {
    let rows = sqlx::query(&db.q(
        "SELECT id, nama FROM tahun_ajaran WHERE sekolah_id = $1 AND aktif = 1 LIMIT 1",
    ))
    .bind(sekolah_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .map(|r| (crate::db::col_s(&r, "id"), crate::db::col_s(&r, "nama")))
}

pub fn semester_of_date(tanggal: &str) -> &'static str {
    let month: u32 = tanggal.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(7);
    if month >= 7 {
        "Ganjil"
    } else {
        "Genap"
    }
}

pub fn semester_of_month(month: u32) -> &'static str {
    if month >= 7 {
        "Ganjil"
    } else {
        "Genap"
    }
}

pub async fn is_locked_rapor(
    db: &Db,
    sekolah_id: &str,
    ta_id: &str,
    semester: &str,
    rombel_id: &str,
) -> bool {
    let rows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM kunci_rapor WHERE sekolah_id = $1 AND tahun_ajaran_id = $2 AND semester = $3 AND rombel_id = $4",
    ))
    .bind(sekolah_id)
    .bind(ta_id)
    .bind(semester)
    .bind(rombel_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .map(|r| crate::db::col_i(&r, "c") > 0)
        .unwrap_or(false)
}

/// Bila pengguna tertaut ke data guru yang ditugaskan mengampu mapel+rombel
/// tersebut pada TA/semester itu, kembalikan id guru. Selain itu None.
pub async fn guru_assigned(
    db: &Db,
    user_id: &str,
    mapel_id: &str,
    rombel_id: &str,
    ta_id: &str,
    semester: &str,
) -> Option<String> {
    let rows = sqlx::query(&db.q(
        "SELECT p.guru_id AS gid FROM penugasan_mengajar p \
         JOIN guru g ON g.id = p.guru_id \
         WHERE g.user_id = $1 AND p.mapel_id = $2 AND p.rombel_id = $3 \
           AND p.tahun_ajaran_id = $4 AND p.semester = $5 AND g.aktif = 1 LIMIT 1",
    ))
    .bind(user_id)
    .bind(mapel_id)
    .bind(rombel_id)
    .bind(ta_id)
    .bind(semester)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .and_then(|r| crate::db::col_so(&r, "gid"))
}

/// Guru yang tertaut ke akun pengguna (bila ada).
pub async fn guru_of_user(db: &Db, user_id: &str) -> Option<String> {
    let rows = sqlx::query(&db.q(
        "SELECT id FROM guru WHERE user_id = $1 AND aktif = 1 LIMIT 1",
    ))
    .bind(user_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .next()
        .and_then(|r| crate::db::col_so(&r, "id"))
}

pub fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}
