use crate::db::{col_i, col_io, col_s, col_so};
use sqlx::any::AnyRow;

#[derive(Clone, Debug)]
pub struct Sekolah {
    pub id: String,
    pub nama: String,
    pub npsn: String,
    pub alamat: String,
    pub kepala_nama: String,
    pub kepala_nip: String,
}

#[derive(Clone, Debug)]
pub struct TahunAjaran {
    pub id: String,
    pub nama: String,
    pub aktif: bool,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
}

impl TahunAjaran {
    pub fn from_row(r: &AnyRow) -> Self {
        TahunAjaran {
            id: col_s(r, "id"),
            nama: col_s(r, "nama"),
            aktif: col_i(r, "aktif") != 0,
            tanggal_mulai: col_s(r, "tanggal_mulai"),
            tanggal_selesai: col_s(r, "tanggal_selesai"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Jurusan {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub kaprog_nama: String,
}

impl Jurusan {
    pub fn from_row(r: &AnyRow) -> Self {
        Jurusan {
            id: col_s(r, "id"),
            kode: col_s(r, "kode"),
            nama: col_s(r, "nama"),
            kaprog_nama: col_s(r, "kaprog_nama"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Rombel {
    pub id: String,
    pub tahun_ajaran_id: String,
    pub jurusan_id: String,
    pub nama: String,
    pub tingkat: i64,
    pub wali_nama: String,
    pub wali_user_id: String,
    pub ruang: String,
    pub label: String,
}

impl Rombel {
    pub fn from_row(r: &AnyRow) -> Self {
        Rombel {
            id: col_s(r, "id"),
            tahun_ajaran_id: col_s(r, "tahun_ajaran_id"),
            jurusan_id: col_s(r, "jurusan_id"),
            nama: col_s(r, "nama"),
            tingkat: col_i(r, "tingkat"),
            wali_nama: col_s(r, "wali_nama"),
            wali_user_id: col_s(r, "wali_user_id"),
            ruang: col_s(r, "ruang"),
            label: col_so(r, "label").unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Siswa {
    pub id: String,
    pub sekolah_id: String,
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
    pub tinggi_badan: Option<i64>,
    pub berat_badan: Option<i64>,
    pub keterangan_kesehatan: String,
    pub bahasa_rumah: String,
    pub anak_ke: Option<i64>,
    pub jumlah_saudara: Option<i64>,
    pub status_awal: String,
    pub tanggal_masuk: String,
    pub tahun_masuk: i64,
    pub asal_sekolah: String,
    pub asal_alamat: String,
    pub tahun_lulus_asal: Option<i64>,
    pub ijazah_asal_nomor: String,
    pub rombel_id: String,
    pub jurusan_id: String,
    pub tingkat: i64,
    pub status: String,
    pub jurusan_nama: String,
    pub rombel_nama: String,
}

impl Siswa {
    pub fn from_row(r: &AnyRow) -> Self {
        Siswa {
            id: col_s(r, "id"),
            sekolah_id: col_s(r, "sekolah_id"),
            nomor_induk: col_s(r, "nomor_induk"),
            nis: col_s(r, "nis"),
            nisn: col_s(r, "nisn"),
            nama: col_s(r, "nama"),
            tempat_lahir: col_s(r, "tempat_lahir"),
            tanggal_lahir: col_s(r, "tanggal_lahir"),
            jenis_kelamin: col_s(r, "jenis_kelamin"),
            agama: col_s(r, "agama"),
            alamat: col_s(r, "alamat"),
            telepon: col_s(r, "telepon"),
            email: col_s(r, "email"),
            gol_darah: col_s(r, "gol_darah"),
            tinggi_badan: col_io(r, "tinggi_badan"),
            berat_badan: col_io(r, "berat_badan"),
            keterangan_kesehatan: col_s(r, "keterangan_kesehatan"),
            bahasa_rumah: col_s(r, "bahasa_rumah"),
            anak_ke: col_io(r, "anak_ke"),
            jumlah_saudara: col_io(r, "jumlah_saudara"),
            status_awal: col_s(r, "status_awal"),
            tanggal_masuk: col_s(r, "tanggal_masuk"),
            tahun_masuk: col_i(r, "tahun_masuk"),
            asal_sekolah: col_s(r, "asal_sekolah"),
            asal_alamat: col_s(r, "asal_alamat"),
            tahun_lulus_asal: col_io(r, "tahun_lulus_asal"),
            ijazah_asal_nomor: col_s(r, "ijazah_asal_nomor"),
            rombel_id: col_s(r, "rombel_id"),
            jurusan_id: col_s(r, "jurusan_id"),
            tingkat: col_i(r, "tingkat"),
            status: col_s(r, "status"),
            jurusan_nama: col_so(r, "jurusan_nama").unwrap_or_default(),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
        }
    }

    pub fn locked(&self) -> bool {
        self.status != "Aktif"
    }

    pub fn tingkat_label(&self) -> String {
        tingkat_nama(self.tingkat)
    }
}

pub fn tingkat_nama(t: i64) -> String {
    match t {
        10 => "X".to_string(),
        11 => "XI".to_string(),
        12 => "XII".to_string(),
        _ => t.to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct OrangTua {
    pub id: String,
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

impl OrangTua {
    pub fn from_row(r: &AnyRow) -> Self {
        OrangTua {
            id: col_s(r, "id"),
            hubungan: col_s(r, "hubungan"),
            nama: col_s(r, "nama"),
            nik: col_s(r, "nik"),
            pendidikan: col_s(r, "pendidikan"),
            pekerjaan: col_s(r, "pekerjaan"),
            penghasilan: col_s(r, "penghasilan"),
            agama: col_s(r, "agama"),
            alamat: col_s(r, "alamat"),
            telepon: col_s(r, "telepon"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pendidikan {
    pub id: String,
    pub jenjang: String,
    pub nama_sekolah: String,
    pub alamat: String,
    pub tahun_lulus: Option<i64>,
    pub nomor_ijazah: String,
}

impl Pendidikan {
    pub fn from_row(r: &AnyRow) -> Self {
        Pendidikan {
            id: col_s(r, "id"),
            jenjang: col_s(r, "jenjang"),
            nama_sekolah: col_s(r, "nama_sekolah"),
            alamat: col_s(r, "alamat"),
            tahun_lulus: col_io(r, "tahun_lulus"),
            nomor_ijazah: col_s(r, "nomor_ijazah"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct KelasHistory {
    pub id: String,
    pub tahun_ajaran_nama: String,
    pub rombel_nama: String,
    pub jurusan_nama: String,
    pub tingkat: i64,
    pub wali_nama: String,
    pub status: String,
    pub catatan: String,
    pub berlaku_dari: String,
    pub berlaku_sampai: String,
}

impl KelasHistory {
    pub fn from_row(r: &AnyRow) -> Self {
        KelasHistory {
            id: col_s(r, "id"),
            tahun_ajaran_nama: col_so(r, "tahun_ajaran_nama").unwrap_or_default(),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
            jurusan_nama: col_so(r, "jurusan_nama").unwrap_or_default(),
            tingkat: col_i(r, "tingkat"),
            wali_nama: col_s(r, "wali_nama"),
            status: col_s(r, "status"),
            catatan: col_s(r, "catatan"),
            berlaku_dari: col_s(r, "berlaku_dari"),
            berlaku_sampai: col_s(r, "berlaku_sampai"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Prestasi {
    pub id: String,
    pub tanggal: String,
    pub nama: String,
    pub tingkat: String,
    pub penyelenggara: String,
    pub keterangan: String,
}

impl Prestasi {
    pub fn from_row(r: &AnyRow) -> Self {
        Prestasi {
            id: col_s(r, "id"),
            tanggal: col_s(r, "tanggal"),
            nama: col_s(r, "nama"),
            tingkat: col_s(r, "tingkat"),
            penyelenggara: col_s(r, "penyelenggara"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pelanggaran {
    pub id: String,
    pub tanggal: String,
    pub jenis: String,
    pub keterangan: String,
    pub sanksi: String,
    pub poin: i64,
    pub dilaporkan_oleh: String,
}

impl Pelanggaran {
    pub fn from_row(r: &AnyRow) -> Self {
        Pelanggaran {
            id: col_s(r, "id"),
            tanggal: col_s(r, "tanggal"),
            jenis: col_s(r, "jenis"),
            keterangan: col_s(r, "keterangan"),
            sanksi: col_s(r, "sanksi"),
            poin: col_i(r, "poin"),
            dilaporkan_oleh: col_s(r, "dilaporkan_oleh"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pkl {
    pub id: String,
    pub industri: String,
    pub alamat_industri: String,
    pub pembimbing_industri: String,
    pub guru_pembimbing: String,
    pub mulai: String,
    pub selesai: String,
    pub nilai: String,
    pub keterangan: String,
}

impl Pkl {
    pub fn from_row(r: &AnyRow) -> Self {
        Pkl {
            id: col_s(r, "id"),
            industri: col_s(r, "industri"),
            alamat_industri: col_s(r, "alamat_industri"),
            pembimbing_industri: col_s(r, "pembimbing_industri"),
            guru_pembimbing: col_s(r, "guru_pembimbing"),
            mulai: col_s(r, "mulai"),
            selesai: col_s(r, "selesai"),
            nilai: col_s(r, "nilai"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ukk {
    pub id: String,
    pub skema: String,
    pub lsp: String,
    pub tanggal: String,
    pub hasil: String,
    pub nomor_sertifikat: String,
    pub nilai: String,
}

impl Ukk {
    pub fn from_row(r: &AnyRow) -> Self {
        Ukk {
            id: col_s(r, "id"),
            skema: col_s(r, "skema"),
            lsp: col_s(r, "lsp"),
            tanggal: col_s(r, "tanggal"),
            hasil: col_s(r, "hasil"),
            nomor_sertifikat: col_s(r, "nomor_sertifikat"),
            nilai: col_s(r, "nilai"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mutasi {
    pub id: String,
    pub jenis: String,
    pub tanggal: String,
    pub sekolah_lawan: String,
    pub alasan: String,
    pub nomor_surat: String,
    pub keterangan: String,
}

impl Mutasi {
    pub fn from_row(r: &AnyRow) -> Self {
        Mutasi {
            id: col_s(r, "id"),
            jenis: col_s(r, "jenis"),
            tanggal: col_s(r, "tanggal"),
            sekolah_lawan: col_s(r, "sekolah_lawan"),
            alasan: col_s(r, "alasan"),
            nomor_surat: col_s(r, "nomor_surat"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Kelulusan {
    pub id: String,
    pub tahun: i64,
    pub tanggal_lulus: String,
    pub nomor_ijazah: String,
    pub nomor_transkrip: String,
    pub predikat: String,
    pub tindak_lanjut: String,
}

impl Kelulusan {
    pub fn from_row(r: &AnyRow) -> Self {
        Kelulusan {
            id: col_s(r, "id"),
            tahun: col_i(r, "tahun"),
            tanggal_lulus: col_s(r, "tanggal_lulus"),
            nomor_ijazah: col_s(r, "nomor_ijazah"),
            nomor_transkrip: col_s(r, "nomor_transkrip"),
            predikat: col_s(r, "predikat"),
            tindak_lanjut: col_s(r, "tindak_lanjut"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Dokumen {
    pub id: String,
    pub jenis: String,
    pub nama_asli: String,
    pub nama_file: String,
    pub mime: String,
    pub ukuran: i64,
    pub uploaded_by: String,
    pub created_at: String,
}

impl Dokumen {
    pub fn from_row(r: &AnyRow) -> Self {
        Dokumen {
            id: col_s(r, "id"),
            jenis: col_s(r, "jenis"),
            nama_asli: col_s(r, "nama_asli"),
            nama_file: col_s(r, "nama_file"),
            mime: col_s(r, "mime"),
            ukuran: col_i(r, "ukuran"),
            uploaded_by: col_s(r, "uploaded_by"),
            created_at: col_s(r, "created_at"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct UserRow {
    pub id: String,
    pub nama: String,
    pub username: String,
    pub role: String,
    pub aktif: bool,
    pub rombel_id: String,
    pub rombel_nama: String,
    pub created_at: String,
}

impl UserRow {
    pub fn from_row(r: &AnyRow) -> Self {
        UserRow {
            id: col_s(r, "id"),
            nama: col_s(r, "nama"),
            username: col_s(r, "username"),
            role: col_s(r, "role"),
            aktif: col_i(r, "aktif") != 0,
            rombel_id: col_so(r, "rombel_id").unwrap_or_default(),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
            created_at: col_s(r, "created_at"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AuditRow {
    pub nama_user: String,
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: String,
    pub detail: String,
    pub created_at: String,
}

impl AuditRow {
    pub fn from_row(r: &AnyRow) -> Self {
        AuditRow {
            nama_user: col_s(r, "nama_user"),
            aksi: col_s(r, "aksi"),
            entitas: col_s(r, "entitas"),
            entitas_id: col_s(r, "entitas_id"),
            detail: col_s(r, "detail"),
            created_at: col_s(r, "created_at"),
        }
    }
}

pub const SISWA_SELECT: &str = "SELECT s.*, j.nama AS jurusan_nama, r.nama AS rombel_nama \
    FROM siswa s \
    LEFT JOIN jurusan j ON j.id = s.jurusan_id \
    LEFT JOIN rombel r ON r.id = s.rombel_id";

/// Validasi NISN: tepat 10 digit angka (bila diisi).
pub fn valid_nisn(nisn: &str) -> bool {
    nisn.len() == 10 && nisn.chars().all(|c| c.is_ascii_digit())
}

/// Validasi tanggal YYYY-MM-DD yang masuk akal.
pub fn valid_tanggal(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

#[derive(Clone, Debug)]
pub struct CatatanWali {
    pub id: String,
    pub tanggal: String,
    pub semester: String,
    pub catatan: String,
    pub oleh_nama: String,
    pub created_at: String,
}

impl CatatanWali {
    pub fn from_row(r: &AnyRow) -> Self {
        CatatanWali {
            id: col_s(r, "id"),
            tanggal: col_s(r, "tanggal"),
            semester: col_s(r, "semester"),
            catatan: col_s(r, "catatan"),
            oleh_nama: col_s(r, "oleh_nama"),
            created_at: col_s(r, "created_at"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CatatanBk {
    pub id: String,
    pub tanggal: String,
    pub kategori: String,
    pub catatan: String,
    pub oleh_nama: String,
    pub created_at: String,
}

impl CatatanBk {
    pub fn from_row(r: &AnyRow) -> Self {
        CatatanBk {
            id: col_s(r, "id"),
            tanggal: col_s(r, "tanggal"),
            kategori: col_s(r, "kategori"),
            catatan: col_s(r, "catatan"),
            oleh_nama: col_s(r, "oleh_nama"),
            created_at: col_s(r, "created_at"),
        }
    }
}

// ---------- Fase 3: GTK, kurikulum, jadwal, absensi, nilai ----------

#[derive(Clone, Debug)]
pub struct Guru {
    pub id: String,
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
    pub aktif: bool,
}

impl Guru {
    pub fn from_row(r: &AnyRow) -> Self {
        Guru {
            id: col_s(r, "id"),
            user_id: col_so(r, "user_id").unwrap_or_default(),
            nama: col_s(r, "nama"),
            nip: col_s(r, "nip"),
            nuptk: col_s(r, "nuptk"),
            jenis_kelamin: col_s(r, "jenis_kelamin"),
            agama: col_s(r, "agama"),
            alamat: col_s(r, "alamat"),
            telepon: col_s(r, "telepon"),
            email: col_s(r, "email"),
            status_kepegawaian: col_s(r, "status_kepegawaian"),
            jabatan: col_s(r, "jabatan"),
            bidang_keahlian: col_s(r, "bidang_keahlian"),
            sertifikat_no: col_s(r, "sertifikat_no"),
            sertifikat_mapel: col_s(r, "sertifikat_mapel"),
            aktif: col_i(r, "aktif") != 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mapel {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub kelompok: String,
    pub kurikulum: String,
    pub fase: String,
    pub jurusan_id: String,
    pub jurusan_nama: String,
    pub tingkat: Option<i64>,
}

impl Mapel {
    pub fn from_row(r: &AnyRow) -> Self {
        Mapel {
            id: col_s(r, "id"),
            kode: col_s(r, "kode"),
            nama: col_s(r, "nama"),
            kelompok: col_s(r, "kelompok"),
            kurikulum: col_s(r, "kurikulum"),
            fase: col_s(r, "fase"),
            jurusan_id: col_so(r, "jurusan_id").unwrap_or_default(),
            jurusan_nama: col_so(r, "jurusan_nama").unwrap_or_default(),
            tingkat: col_io(r, "tingkat"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Penugasan {
    pub id: String,
    pub tahun_ajaran_nama: String,
    pub semester: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub jp_per_minggu: i64,
    pub sk_nomor: String,
    pub keterangan: String,
}

impl Penugasan {
    pub fn from_row(r: &AnyRow) -> Self {
        Penugasan {
            id: col_s(r, "id"),
            tahun_ajaran_nama: col_so(r, "tahun_ajaran_nama").unwrap_or_default(),
            semester: col_s(r, "semester"),
            mapel_nama: col_so(r, "mapel_nama").unwrap_or_default(),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
            jp_per_minggu: col_i(r, "jp_per_minggu"),
            sk_nomor: col_s(r, "sk_nomor"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PeranGuru {
    pub id: String,
    pub peran: String,
    pub tahun_ajaran_nama: String,
    pub semester: String,
    pub keterangan: String,
    pub rombel_nama: String,
}

impl PeranGuru {
    pub fn from_row(r: &AnyRow) -> Self {
        PeranGuru {
            id: col_s(r, "id"),
            peran: col_s(r, "peran"),
            tahun_ajaran_nama: col_so(r, "tahun_ajaran_nama").unwrap_or_default(),
            semester: col_s(r, "semester"),
            keterangan: col_s(r, "keterangan"),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Jadwal {
    pub id: String,
    pub hari: i64,
    pub jp_mulai: i64,
    pub jp_selesai: i64,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub guru_nama: String,
    pub ruang: String,
    pub keterangan: String,
}

impl Jadwal {
    pub fn from_row(r: &AnyRow) -> Self {
        Jadwal {
            id: col_s(r, "id"),
            hari: col_i(r, "hari"),
            jp_mulai: col_i(r, "jp_mulai"),
            jp_selesai: col_i(r, "jp_selesai"),
            mapel_nama: col_so(r, "mapel_nama").unwrap_or_default(),
            rombel_nama: col_so(r, "rombel_nama").unwrap_or_default(),
            guru_nama: col_so(r, "guru_nama").unwrap_or_default(),
            ruang: col_s(r, "ruang"),
            keterangan: col_s(r, "keterangan"),
        }
    }
}

pub fn hari_nama(h: i64) -> String {
    match h {
        1 => "Senin".to_string(),
        2 => "Selasa".to_string(),
        3 => "Rabu".to_string(),
        4 => "Kamis".to_string(),
        5 => "Jumat".to_string(),
        6 => "Sabtu".to_string(),
        7 => "Minggu".to_string(),
        _ => format!("Hari {}", h),
    }
}

#[derive(Clone, Debug)]
pub struct Nilai {
    pub id: String,
    pub ta_id: String,
    pub mapel_id: String,
    pub mapel_nama: String,
    pub komponen: String,
    pub nilai_x100: i64,
    pub predikat: String,
    pub deskripsi: String,
    pub guru_nama: String,
    pub tahun_ajaran_nama: String,
    pub semester: String,
}

impl Nilai {
    pub fn from_row(r: &AnyRow) -> Self {
        Nilai {
            id: col_s(r, "id"),
            ta_id: col_so(r, "ta_id").unwrap_or_else(|| col_s(r, "tahun_ajaran_id")),
            mapel_id: col_s(r, "mapel_id"),
            mapel_nama: col_so(r, "mapel_nama").unwrap_or_default(),
            komponen: col_s(r, "komponen"),
            nilai_x100: col_i(r, "nilai_x100"),
            predikat: col_s(r, "predikat"),
            deskripsi: col_s(r, "deskripsi"),
            guru_nama: col_so(r, "guru_nama").unwrap_or_default(),
            tahun_ajaran_nama: col_so(r, "tahun_ajaran_nama").unwrap_or_default(),
            semester: col_s(r, "semester"),
        }
    }
}

pub fn nilai_label(x100: i64) -> String {
    let whole = x100 / 100;
    let frac = x100 % 100;
    if frac == 0 {
        format!("{}", whole)
    } else if frac % 10 == 0 {
        format!("{}.{}", whole, frac / 10)
    } else {
        format!("{}.{:02}", whole, frac)
    }
}

pub fn predikat_dari(x100: i64) -> &'static str {
    if x100 >= 9000 {
        "A"
    } else if x100 >= 8000 {
        "B"
    } else if x100 >= 7500 {
        "C"
    } else {
        "D"
    }
}

#[derive(Clone, Debug)]
pub struct RekapSemester {
    pub rata_rata_x100: i64,
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub predikat_sikap: String,
    pub catatan_wali: String,
}

impl RekapSemester {
    pub fn from_row(r: &AnyRow) -> Self {
        RekapSemester {
            rata_rata_x100: col_i(r, "rata_rata_x100"),
            hadir: col_i(r, "hadir"),
            izin: col_i(r, "izin"),
            sakit: col_i(r, "sakit"),
            alpa: col_i(r, "alpa"),
            predikat_sikap: col_s(r, "predikat_sikap"),
            catatan_wali: col_s(r, "catatan_wali"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Industri {
    pub id: String,
    pub user_id: String,
    pub nama: String,
    pub alamat: String,
    pub kontak: String,
    pub penanggung_jawab: String,
    pub mou_nomor: String,
    pub mou_mulai: String,
    pub mou_selesai: String,
    pub aktif: bool,
}

impl Industri {
    pub fn from_row(r: &AnyRow) -> Self {
        Industri {
            id: col_s(r, "id"),
            user_id: col_so(r, "user_id").unwrap_or_default(),
            nama: col_s(r, "nama"),
            alamat: col_s(r, "alamat"),
            kontak: col_s(r, "kontak"),
            penanggung_jawab: col_s(r, "penanggung_jawab"),
            mou_nomor: col_s(r, "mou_nomor"),
            mou_mulai: col_s(r, "mou_mulai"),
            mou_selesai: col_s(r, "mou_selesai"),
            aktif: col_i(r, "aktif") != 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct JurnalPkl {
    pub id: String,
    pub tanggal: String,
    pub kegiatan: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub disetujui: bool,
    pub komentar_guru: String,
    pub industri_nama: String,
}

impl JurnalPkl {
    pub fn from_row(r: &AnyRow) -> Self {
        JurnalPkl {
            id: col_s(r, "id"),
            tanggal: col_s(r, "tanggal"),
            kegiatan: col_s(r, "kegiatan"),
            jam_mulai: col_s(r, "jam_mulai"),
            jam_selesai: col_s(r, "jam_selesai"),
            disetujui: col_i(r, "disetujui") != 0,
            komentar_guru: col_s(r, "komentar_guru"),
            industri_nama: col_so(r, "industri_nama").unwrap_or_default(),
        }
    }
}

// ---------- Fase 4: PPDB & Keuangan ----------

#[derive(Clone, Debug)]
pub struct PpdbPendaftar {
    pub id: String,
    pub gelombang_id: String,
    pub nomor_daftar: String,
    pub token_cek: String,
    pub jalur: String,
    pub jurusan_id: String,
    pub jurusan_nama: String,
    pub nama: String,
    pub nisn: String,
    pub nik: String,
    pub tempat_lahir: String,
    pub tanggal_lahir: String,
    pub jenis_kelamin: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub email: String,
    pub asal_sekolah: String,
    pub nama_ayah: String,
    pub nama_ibu: String,
    pub nilai_seleksi: String,
    pub status: String,
    pub catatan: String,
    pub siswa_id: String,
    pub created_at: String,
}

impl PpdbPendaftar {
    pub fn from_row(r: &AnyRow) -> Self {
        PpdbPendaftar {
            id: col_s(r, "id"),
            gelombang_id: col_s(r, "gelombang_id"),
            nomor_daftar: col_s(r, "nomor_daftar"),
            token_cek: col_s(r, "token_cek"),
            jalur: col_s(r, "jalur"),
            jurusan_id: col_so(r, "jurusan_id").unwrap_or_default(),
            jurusan_nama: col_so(r, "jurusan_nama").unwrap_or_default(),
            nama: col_s(r, "nama"),
            nisn: col_s(r, "nisn"),
            nik: col_s(r, "nik"),
            tempat_lahir: col_s(r, "tempat_lahir"),
            tanggal_lahir: col_s(r, "tanggal_lahir"),
            jenis_kelamin: col_s(r, "jenis_kelamin"),
            agama: col_s(r, "agama"),
            alamat: col_s(r, "alamat"),
            telepon: col_s(r, "telepon"),
            email: col_s(r, "email"),
            asal_sekolah: col_s(r, "asal_sekolah"),
            nama_ayah: col_s(r, "nama_ayah"),
            nama_ibu: col_s(r, "nama_ibu"),
            nilai_seleksi: col_s(r, "nilai_seleksi"),
            status: col_s(r, "status"),
            catatan: col_s(r, "catatan"),
            siswa_id: col_so(r, "siswa_id").unwrap_or_default(),
            created_at: col_s(r, "created_at"),
        }
    }
}

pub const PENDAFTAR_SELECT: &str = "SELECT p.*, j.nama AS jurusan_nama \
    FROM ppdb_pendaftar p LEFT JOIN jurusan j ON j.id = p.jurusan_id";

#[derive(Clone, Debug)]
pub struct JenisTagihan {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub nominal: i64,
    pub frekuensi: String,
    pub konteks: String,
    pub tahun_ajaran_id: String,
    pub aktif: bool,
}

impl JenisTagihan {
    pub fn from_row(r: &AnyRow) -> Self {
        JenisTagihan {
            id: col_s(r, "id"),
            kode: col_s(r, "kode"),
            nama: col_s(r, "nama"),
            nominal: col_i(r, "nominal"),
            frekuensi: col_s(r, "frekuensi"),
            konteks: col_s(r, "konteks"),
            tahun_ajaran_id: col_so(r, "tahun_ajaran_id").unwrap_or_default(),
            aktif: col_i(r, "aktif") != 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tagihan {
    pub id: String,
    pub siswa_id: String,
    pub siswa_nama: String,
    pub nomor_induk: String,
    pub pendaftar_nama: String,
    pub jenis_nama: String,
    pub periode: String,
    pub nominal: i64,
    pub dibayar: i64,
    pub status: String,
    pub jatuh_tempo: String,
}

impl Tagihan {
    pub fn from_row(r: &AnyRow) -> Self {
        Tagihan {
            id: col_s(r, "id"),
            siswa_id: col_so(r, "siswa_id").unwrap_or_default(),
            siswa_nama: col_so(r, "siswa_nama").unwrap_or_default(),
            nomor_induk: col_so(r, "nomor_induk").unwrap_or_default(),
            pendaftar_nama: col_so(r, "pendaftar_nama").unwrap_or_default(),
            jenis_nama: col_so(r, "jenis_nama").unwrap_or_default(),
            periode: col_s(r, "periode"),
            nominal: col_i(r, "nominal"),
            dibayar: col_i(r, "dibayar"),
            status: col_s(r, "status"),
            jatuh_tempo: col_s(r, "jatuh_tempo"),
        }
    }
}

pub const TAGIHAN_SELECT: &str = "SELECT t.*, s.nama AS siswa_nama, s.nomor_induk AS nomor_induk, \
    pp.nama AS pendaftar_nama, jt.nama AS jenis_nama, \
    COALESCE((SELECT SUM(p.jumlah) FROM pembayaran p WHERE p.tagihan_id = t.id AND p.status = 'Terverifikasi'),0) AS dibayar \
    FROM tagihan t \
    LEFT JOIN siswa s ON s.id = t.siswa_id \
    LEFT JOIN ppdb_pendaftar pp ON pp.id = t.pendaftar_id \
    LEFT JOIN jenis_tagihan jt ON jt.id = t.jenis_tagihan_id";

#[derive(Clone, Debug)]
pub struct Pembayaran {
    pub id: String,
    pub tagihan_id: String,
    pub siswa_nama: String,
    pub jenis_nama: String,
    pub jumlah: i64,
    pub metode: String,
    pub kanal: String,
    pub gateway_ref: String,
    pub bukti_nomor: String,
    pub dibayar_oleh: String,
    pub status: String,
    pub nomor_kuitansi: String,
    pub dicatat_oleh_nama: String,
    pub dicatat_oleh_user: String,
    pub created_at: String,
}

impl Pembayaran {
    pub fn from_row(r: &AnyRow) -> Self {
        Pembayaran {
            id: col_s(r, "id"),
            tagihan_id: col_s(r, "tagihan_id"),
            siswa_nama: col_so(r, "siswa_nama")
                .unwrap_or_else(|| col_so(r, "pendaftar_nama").unwrap_or_default()),
            jenis_nama: col_so(r, "jenis_nama").unwrap_or_default(),
            jumlah: col_i(r, "jumlah"),
            metode: col_s(r, "metode"),
            kanal: col_s(r, "kanal"),
            gateway_ref: col_s(r, "gateway_ref"),
            bukti_nomor: col_s(r, "bukti_nomor"),
            dibayar_oleh: col_s(r, "dibayar_oleh"),
            status: col_s(r, "status"),
            nomor_kuitansi: col_s(r, "nomor_kuitansi"),
            dicatat_oleh_nama: col_s(r, "dicatat_oleh_nama"),
            dicatat_oleh_user: col_s(r, "dicatat_oleh_user"),
            created_at: col_s(r, "created_at"),
        }
    }
}

pub const PEMBAYARAN_SELECT: &str = "SELECT p.*, s.nama AS siswa_nama, pp.nama AS pendaftar_nama, jt.nama AS jenis_nama \
    FROM pembayaran p \
    JOIN tagihan t ON t.id = p.tagihan_id \
    LEFT JOIN siswa s ON s.id = t.siswa_id \
    LEFT JOIN ppdb_pendaftar pp ON pp.id = t.pendaftar_id \
    LEFT JOIN jenis_tagihan jt ON jt.id = t.jenis_tagihan_id";
