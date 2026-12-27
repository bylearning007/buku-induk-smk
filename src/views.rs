use crate::auth::{role_label_of, AuthUser};
use crate::models::{
    AuditRow, KelasHistory, Kelulusan, Mutasi, OrangTua, Pelanggaran, Pendidikan, Pkl, Prestasi,
    Ukk,
};
use askama::Template;

#[derive(Clone, Debug)]
pub struct Shell {
    pub page_title: String,
    pub user_nama: String,
    pub role_label: String,
    pub show_master: bool,
    pub show_pengguna: bool,
    pub show_audit: bool,
    pub show_wali: bool,
    pub show_bk: bool,
    pub show_setujui: bool,
    pub show_import: bool,
    pub show_backup: bool,
    pub show_guru: bool,
    pub show_kurikulum: bool,
    pub show_jadwal: bool,
    pub show_absensi: bool,
    pub show_rapor: bool,
    pub show_mengajar: bool,
    pub show_ppdb_admin: bool,
    pub show_keuangan: bool,
    pub show_portal: bool,
    pub show_portal_ortu: bool,
    pub show_portal_industri: bool,
    pub notif_count: i64,
    pub flash: Option<String>,
}

impl Shell {
    pub fn new(user: &AuthUser, title: &str, flash: Option<String>) -> Self {
        Shell {
            page_title: title.to_string(),
            user_nama: user.nama.clone(),
            role_label: user.role_label(),
            show_master: user.can_master(),
            show_pengguna: user.can_pengguna(),
            show_audit: user.can_audit(),
            show_wali: user.is_wali(),
            show_bk: user.is_bk(),
            show_setujui: user.is_kepsek() || user.is_tu(),
            show_import: user.is_tu() || user.is_operator(),
            show_backup: user.is_tu(),
            show_guru: user.is_tu() || user.is_operator() || user.is_kepsek(),
            show_kurikulum: user.is_tu()
                || user.is_operator()
                || user.is_kepsek()
                || user.is_wakasis(),
            show_jadwal: true,
            show_absensi: user.is_tu() || user.is_wakasis() || user.is_wali() || user.is_kepsek(),
            show_rapor: user.is_tu()
                || user.is_kepsek()
                || user.is_wakasis()
                || user.is_wali()
                || user.role == "guru",
            show_mengajar: false,
            show_ppdb_admin: user.is_tu()
                || user.is_operator()
                || user.is_wakasis()
                || user.is_kepsek(),
            show_keuangan: user.is_tu() || user.role == "bendahara" || user.is_kepsek(),
            show_portal: user.role == "siswa",
            show_portal_ortu: user.role == "orang_tua",
            show_portal_industri: user.role == "industri",
            notif_count: 0,
            flash: flash.filter(|s| !s.is_empty()),
        }
    }
}

/// Shell lengkap dengan jumlah notifikasi belum dibaca milik pengguna.
pub async fn shell_for(
    db: &crate::db::Db,
    user: &AuthUser,
    title: &str,
    flash: Option<String>,
) -> Shell {
    let mut shell = Shell::new(user, title, flash);
    let rows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM notifications WHERE user_id = $1 AND dibaca = 0",
    ))
    .bind(&user.user_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    shell.notif_count = rows
        .into_iter()
        .next()
        .map(|r| crate::db::col_i(&r, "c"))
        .unwrap_or(0);
    // Menu "Mengajar Saya" tampil bila akun tertaut ke data guru.
    let grows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM guru WHERE user_id = $1 AND aktif = 1",
    ))
    .bind(&user.user_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    shell.show_mengajar = grows
        .into_iter()
        .next()
        .map(|r| crate::db::col_i(&r, "c") > 0)
        .unwrap_or(false);
    shell
}

#[derive(Clone, Debug, Default)]
pub struct StatItem {
    pub label: String,
    pub jumlah: i64,
    pub persen: i64,
}

#[derive(Clone, Debug)]
pub struct SiswaItem {
    pub id: String,
    pub nomor_induk: String,
    pub nisn: String,
    pub nama: String,
    pub jurusan_nama: String,
    pub tingkat_label: String,
    pub rombel_nama: String,
    pub status: String,
    pub status_class: String,
    pub tahun_masuk: i64,
}

pub fn status_class(status: &str) -> String {
    match status {
        "Aktif" => "badge-green".to_string(),
        "Lulus" => "badge-blue".to_string(),
        "Mutasi Keluar" => "badge-amber".to_string(),
        _ => "badge-gray".to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct SiswaDetailView {
    pub id: String,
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
    pub keterangan_kesehatan: String,
    pub bahasa_rumah: String,
    pub anak_ke: String,
    pub jumlah_saudara: String,
    pub status_awal: String,
    pub tanggal_masuk: String,
    pub asal_sekolah: String,
    pub asal_alamat: String,
    pub tahun_lulus_asal: String,
    pub ijazah_asal_nomor: String,
    pub jurusan_nama: String,
    pub rombel_nama: String,
    pub tingkat_label: String,
    pub status: String,
    pub status_class: String,
    pub locked: bool,
    pub can_edit: bool,
    pub can_unlock: bool,
    pub can_catatan: bool,
    pub can_mutasi: bool,
    pub can_kelulusan: bool,
    pub can_dokumen: bool,
    pub can_cetak: bool,
    pub can_view_wali_notes: bool,
    pub can_write_wali: bool,
    pub can_bk_notes: bool,
    pub can_bk_write: bool,
    pub can_request_unlock: bool,
    pub can_input_nilai: bool,
    pub can_keuangan_full: bool,
    pub can_keuangan_flag: bool,
}

#[derive(Clone, Debug)]
pub struct OrangTuaView {
    pub id: String,
    pub hubungan: String,
    pub nama: String,
    pub nik_display: String,
    pub pendidikan: String,
    pub pekerjaan: String,
    pub penghasilan: String,
    pub agama: String,
    pub alamat: String,
    pub telepon: String,
    pub keterangan: String,
}

impl From<&OrangTua> for OrangTuaView {
    fn from(o: &OrangTua) -> Self {
        OrangTuaView {
            id: o.id.clone(),
            hubungan: o.hubungan.clone(),
            nama: o.nama.clone(),
            nik_display: o.nik.clone(),
            pendidikan: o.pendidikan.clone(),
            pekerjaan: o.pekerjaan.clone(),
            penghasilan: o.penghasilan.clone(),
            agama: o.agama.clone(),
            alamat: o.alamat.clone(),
            telepon: o.telepon.clone(),
            keterangan: o.keterangan.clone(),
        }
    }
}

pub fn mask_nik(nik: &str) -> String {
    if nik.len() <= 8 {
        return nik.to_string();
    }
    let hidden: String = nik.chars().skip(4).take(nik.len() - 8).map(|_| '*').collect();
    format!("{}{}{}", &nik[..4], hidden, &nik[nik.len() - 4..])
}

#[derive(Clone, Debug)]
pub struct PendidikanView {
    pub id: String,
    pub jenjang: String,
    pub nama_sekolah: String,
    pub alamat: String,
    pub tahun_lulus_label: String,
    pub nomor_ijazah: String,
}

impl From<&Pendidikan> for PendidikanView {
    fn from(p: &Pendidikan) -> Self {
        PendidikanView {
            id: p.id.clone(),
            jenjang: p.jenjang.clone(),
            nama_sekolah: p.nama_sekolah.clone(),
            alamat: p.alamat.clone(),
            tahun_lulus_label: p.tahun_lulus.map(|v| v.to_string()).unwrap_or_default(),
            nomor_ijazah: p.nomor_ijazah.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct JurusanOpt {
    pub id: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct TahunOpt {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct Opt {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct FormValues {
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
    pub bahasa_rumah: String,
    pub keterangan_kesehatan: String,
}

// ---------- Templates ----------

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTemplate {
    pub error: Option<String>,
    pub sekolah_nama: String,
}

#[derive(Template)]
#[template(path = "error.html")]
pub struct ErrorTemplate {
    pub kode: String,
    pub pesan: String,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct DashboardTemplate {
    pub shell: Shell,
    pub total_aktif: i64,
    pub total_semua: i64,
    pub total_jurusan: i64,
    pub stat_jurusan: Vec<StatItem>,
    pub stat_status: Vec<StatItem>,
    pub tren_angkatan: Vec<StatItem>,
    pub recent_audit: Vec<AuditRow>,
}

#[derive(Template)]
#[template(path = "siswa_list.html")]
pub struct SiswaListTemplate {
    pub shell: Shell,
    pub students: Vec<SiswaItem>,
    pub q: String,
    pub f_jurusan: String,
    pub f_tingkat: String,
    pub f_status: String,
    pub f_tahun: String,
    pub page: i64,
    pub total_pages: i64,
    pub total_data: i64,
    pub jurusan_list: Vec<JurusanOpt>,
    pub tahun_list: Vec<TahunOpt>,
    pub can_create: bool,
}

#[derive(Template)]
#[template(path = "siswa_form.html")]
pub struct SiswaFormTemplate {
    pub shell: Shell,
    pub jurusan_list: Vec<crate::models::Jurusan>,
    pub rombel_list: Vec<Opt>,
    pub tahun_default: String,
    pub error: Option<String>,
    pub v: FormValues,
}

#[derive(Template)]
#[template(path = "siswa_detail.html")]
pub struct SiswaDetailTemplate {
    pub shell: Shell,
    pub siswa: SiswaDetailView,
    pub orang_tua: Vec<OrangTuaView>,
    pub pendidikan: Vec<PendidikanView>,
    pub riwayat: Vec<KelasHistory>,
    pub prestasi: Vec<Prestasi>,
    pub pelanggaran: Vec<Pelanggaran>,
    pub pkl: Vec<Pkl>,
    pub ukk: Vec<Ukk>,
    pub mutasi: Vec<Mutasi>,
    pub kelulusan: Option<Kelulusan>,
    pub dokumen: Vec<crate::models::Dokumen>,
    pub total_poin: i64,
    pub catatan_wali: Vec<crate::models::CatatanWali>,
    pub catatan_bk: Vec<crate::models::CatatanBk>,
    pub rombel_opts: Vec<Opt>,
    pub akun_siswa_label: String,
    pub nilai_rows: Vec<NilaiView>,
    pub nilai_mapel_options: Vec<Opt>,
    pub guru_options: Vec<Opt>,
    pub ta_options: Vec<Opt>,
    pub jurnal_rows: Vec<crate::models::JurnalPkl>,
    pub industri_options: Vec<Opt>,
    pub rekap_terbaru: Option<RekapView>,
    pub tagihan_rows: Vec<TagihanView>,
    pub ada_tunggakan: bool,
}

#[derive(Template)]
#[template(path = "siswa_edit.html")]
pub struct SiswaEditTemplate {
    pub shell: Shell,
    pub v: FormValues,
    pub siswa_id: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RombelView {
    pub id: String,
    pub nama: String,
    pub tingkat_label: String,
    pub jurusan_nama: String,
    pub ta_nama: String,
    pub wali_nama: String,
    pub ruang: String,
}

#[derive(Template)]
#[template(path = "master.html")]
pub struct MasterTemplate {
    pub shell: Shell,
    pub tahun_list: Vec<crate::models::TahunAjaran>,
    pub jurusan_list: Vec<crate::models::Jurusan>,
    pub rombel_list: Vec<RombelView>,
    pub ta_options: Vec<Opt>,
    pub jur_options: Vec<Opt>,
    pub sukses: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UserView {
    pub id: String,
    pub nama: String,
    pub username: String,
    pub role_label: String,
    pub aktif_label: String,
    pub aktif_class: String,
    pub rombel_nama: String,
    pub siswa_nama: String,
    pub created_at: String,
}

impl UserView {
    pub fn role_label(role: &str) -> String {
        role_label_of(role)
    }
}

#[derive(Template)]
#[template(path = "pengguna.html")]
pub struct PenggunaTemplate {
    pub shell: Shell,
    pub users: Vec<UserView>,
    pub rombel_list: Vec<Opt>,
    pub siswa_list: Vec<Opt>,
    pub sukses: Option<String>,
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "audit.html")]
pub struct AuditTemplate {
    pub shell: Shell,
    pub rows: Vec<AuditRow>,
}

#[derive(Template)]
#[template(path = "profil.html")]
pub struct ProfilTemplate {
    pub shell: Shell,
    pub error: Option<String>,
    pub sukses: Option<String>,
    pub tfa_enabled: bool,
    pub tfa_pending_secret: Option<String>,
    pub tfa_otpauth_url: String,
}

#[derive(Clone, Debug)]
pub struct KelasSayaSiswa {
    pub id: String,
    pub nomor_induk: String,
    pub nisn: String,
    pub nama: String,
    pub status: String,
    pub status_class: String,
}

#[derive(Template)]
#[template(path = "kelas_saya.html")]
pub struct KelasSayaTemplate {
    pub shell: Shell,
    pub rombel_nama: String,
    pub tingkat_label: String,
    pub ta_nama: String,
    pub siswa: Vec<KelasSayaSiswa>,
}

#[derive(Clone, Debug)]
pub struct BkSiswaItem {
    pub id: String,
    pub nama: String,
    pub nomor_induk: String,
    pub rombel_nama: String,
    pub tingkat_label: String,
    pub status: String,
    pub poin: i64,
}

#[derive(Template)]
#[template(path = "bk_dashboard.html")]
pub struct BkTemplate {
    pub shell: Shell,
    pub kasus_bulan_ini: i64,
    pub berisiko: Vec<BkSiswaItem>,
    pub tanpa_dokumen: Vec<BkSiswaItem>,
}

#[derive(Clone, Debug)]
pub struct ApprovalView {
    pub id: String,
    pub jenis_label: String,
    pub detail_ringkas: String,
    pub diajukan_oleh_nama: String,
    pub status: String,
    pub status_class: String,
    pub created_at: String,
    pub can_decide: bool,
}

#[derive(Template)]
#[template(path = "persetujuan.html")]
pub struct PersetujuanTemplate {
    pub shell: Shell,
    pub rows: Vec<ApprovalView>,
    pub is_kepsek: bool,
}

#[derive(Clone, Debug)]
pub struct KenaikanRow {
    pub siswa_id: String,
    pub nama: String,
    pub rombel_nama: String,
    pub tingkat_label: String,
    pub sel_naik: bool,
    pub sel_tinggal: bool,
    pub sel_lulus: bool,
}

#[derive(Template)]
#[template(path = "kenaikan.html")]
pub struct KenaikanTemplate {
    pub shell: Shell,
    pub ta_options: Vec<Opt>,
    pub ta_target_id: String,
    pub ta_aktif_nama: String,
    pub rows: Vec<KenaikanRow>,
    pub bisa_ajukan: bool,
    pub pesan: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ImportBatchView {
    pub id: String,
    pub nama_file: String,
    pub status: String,
    pub total: i64,
    pub berhasil: i64,
    pub gagal: i64,
    pub created_at: String,
}

#[derive(Template)]
#[template(path = "import.html")]
pub struct ImportTemplate {
    pub shell: Shell,
    pub batches: Vec<ImportBatchView>,
}

#[derive(Clone, Debug)]
pub struct ImportRowView {
    pub nama: String,
    pub nisn: String,
    pub rombel_label: String,
    pub aksi: String,
}

#[derive(Template)]
#[template(path = "import_preview.html")]
pub struct ImportPreviewTemplate {
    pub shell: Shell,
    pub batch_id: String,
    pub nama_file: String,
    pub valid_count: i64,
    pub errors: Vec<String>,
    pub rows: Vec<ImportRowView>,
}

#[derive(Clone, Debug)]
pub struct NotifikasiView {
    pub id: String,
    pub judul: String,
    pub pesan: String,
    pub dibaca: bool,
    pub created_at: String,
}

#[derive(Template)]
#[template(path = "notifikasi.html")]
pub struct NotifikasiTemplate {
    pub shell: Shell,
    pub rows: Vec<NotifikasiView>,
}

#[derive(Clone, Debug)]
pub struct BackupItem {
    pub nama: String,
    pub ukuran: i64,
    pub modified: String,
}

#[derive(Template)]
#[template(path = "backup.html")]
pub struct BackupTemplate {
    pub shell: Shell,
    pub db_kind: String,
    pub total_siswa: i64,
    pub total_pengguna: i64,
    pub total_dokumen: i64,
    pub total_arsip: String,
    pub backups: Vec<BackupItem>,
}

#[derive(Template)]
#[template(path = "login2fa.html")]
pub struct Login2faTemplate {
    pub error: Option<String>,
}

// ---------- Fase 3 ----------

#[derive(Clone, Debug)]
pub struct GuruItem {
    pub id: String,
    pub nama: String,
    pub nip: String,
    pub nuptk: String,
    pub status_kepegawaian: String,
    pub jabatan: String,
    pub bidang_keahlian: String,
    pub aktif_label: String,
    pub aktif_class: String,
}

#[derive(Template)]
#[template(path = "guru_list.html")]
pub struct GuruListTemplate {
    pub shell: Shell,
    pub rows: Vec<GuruItem>,
    pub user_options: Vec<Opt>,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct PenugasanView {
    pub id: String,
    pub ta_nama: String,
    pub semester: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub jp: i64,
    pub sk_nomor: String,
}

#[derive(Clone, Debug)]
pub struct BebanItem {
    pub label: String,
    pub jp: i64,
    pub jumlah_rombel: i64,
    pub melebihi_batas: bool,
}

#[derive(Clone, Debug)]
pub struct PeranView {
    pub peran: String,
    pub ta_nama: String,
    pub semester: String,
    pub keterangan: String,
    pub rombel_nama: String,
}

#[derive(Clone, Debug)]
pub struct JadwalItemView {
    pub hari_label: String,
    pub jp_label: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub guru_nama: String,
    pub ruang: String,
}

#[derive(Template)]
#[template(path = "guru_detail.html")]
pub struct GuruDetailTemplate {
    pub shell: Shell,
    pub guru: crate::models::Guru,
    pub penugasan: Vec<PenugasanView>,
    pub beban: Vec<BebanItem>,
    pub peran: Vec<PeranView>,
    pub jadwal_saya: Vec<JadwalItemView>,
    pub ta_options: Vec<Opt>,
    pub mapel_options: Vec<Opt>,
    pub rombel_options: Vec<Opt>,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct MapelView {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub kelompok: String,
    pub kurikulum: String,
    pub fase: String,
    pub jurusan_nama: String,
    pub tingkat_label: String,
}

#[derive(Template)]
#[template(path = "kurikulum.html")]
pub struct KurikulumTemplate {
    pub shell: Shell,
    pub rows: Vec<MapelView>,
    pub jurusan_options: Vec<Opt>,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct JadwalView {
    pub id: String,
    pub hari_label: String,
    pub jp_label: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub guru_nama: String,
    pub ruang: String,
}

#[derive(Clone, Debug)]
pub struct PenggantiView {
    pub tanggal: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub guru_asli: String,
    pub guru_pengganti: String,
    pub keterangan: String,
}

#[derive(Template)]
#[template(path = "jadwal.html")]
pub struct JadwalTemplate {
    pub shell: Shell,
    pub rows: Vec<JadwalView>,
    pub logs: Vec<PenggantiView>,
    pub rombel_options: Vec<Opt>,
    pub guru_options: Vec<Opt>,
    pub mapel_options: Vec<Opt>,
    pub can_manage: bool,
    pub ta_nama: String,
    pub semester: String,
}

#[derive(Clone, Debug)]
pub struct AbsensiRow {
    pub siswa_id: String,
    pub nama: String,
    pub nomor_induk: String,
    pub sel_hadir: bool,
    pub sel_izin: bool,
    pub sel_sakit: bool,
    pub sel_alpa: bool,
}

#[derive(Template)]
#[template(path = "absensi.html")]
pub struct AbsensiTemplate {
    pub shell: Shell,
    pub tanggal: String,
    pub rombel_id: String,
    pub rombel_options: Vec<Opt>,
    pub rows: Vec<AbsensiRow>,
    pub sumber_label: String,
    pub jadwal_id: Option<String>,
    pub bisa_simpan: bool,
    pub terkunci: bool,
}

#[derive(Clone, Debug)]
pub struct MengajarItem {
    pub jadwal_id: String,
    pub hari_label: String,
    pub jp_label: String,
    pub mapel_nama: String,
    pub rombel_nama: String,
    pub ruang: String,
}

#[derive(Template)]
#[template(path = "mengajar.html")]
pub struct MengajarTemplate {
    pub shell: Shell,
    pub guru_nama: String,
    pub jadwal_hari_ini: Vec<MengajarItem>,
    pub penugasan: Vec<PenugasanView>,
}

#[derive(Clone, Debug)]
pub struct NilaiView {
    pub id: String,
    pub mapel_nama: String,
    pub komponen: String,
    pub nilai_label: String,
    pub predikat: String,
    pub deskripsi: String,
    pub guru_nama: String,
    pub ta_nama: String,
    pub semester: String,
    pub can_edit: bool,
    pub terkunci: bool,
}

#[derive(Clone, Debug)]
pub struct RekapView {
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub rata_label: String,
    pub predikat_sikap: String,
    pub catatan_wali: String,
}

#[derive(Clone, Debug)]
pub struct RaporRow {
    pub siswa_id: String,
    pub nama: String,
    pub nomor_induk: String,
    pub rata_label: String,
    pub jumlah_nilai: i64,
    pub terbit: bool,
}

#[derive(Template)]
#[template(path = "rapor.html")]
pub struct RaporListTemplate {
    pub shell: Shell,
    pub rombel_options: Vec<Opt>,
    pub ta_options: Vec<Opt>,
    pub rombel_id: String,
    pub ta_id: String,
    pub semester: String,
    pub rows: Vec<RaporRow>,
    pub terkunci: bool,
    pub can_lock: bool,
    pub can_unlock: bool,
}

#[derive(Template)]
#[template(path = "rapor_print.html")]
pub struct RaporPrintTemplate {
    pub sekolah: crate::models::Sekolah,
    pub siswa: SiswaDetailView,
    pub ta_nama: String,
    pub semester: String,
    pub is_snapshot: bool,
    pub nilai_rows: Vec<NilaiView>,
    pub rekap: Option<RekapView>,
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub catatan_wali_latest: String,
    pub tanggal_cetak: String,
}

#[derive(Clone, Debug)]
pub struct TranskripMapel {
    pub mapel_nama: String,
    pub rata_label: String,
    pub predikat: String,
}

#[derive(Template)]
#[template(path = "transkrip.html")]
pub struct TranskripTemplate {
    pub sekolah: crate::models::Sekolah,
    pub siswa: SiswaDetailView,
    pub per_mapel: Vec<TranskripMapel>,
    pub pkl_rows: Vec<crate::models::Pkl>,
    pub ukk_rows: Vec<crate::models::Ukk>,
    pub kelulusan: Option<crate::models::Kelulusan>,
    pub tanggal_cetak: String,
}

#[derive(Clone, Debug)]
pub struct IndustriItem {
    pub id: String,
    pub nama: String,
    pub alamat: String,
    pub kontak: String,
    pub penanggung_jawab: String,
    pub mou_nomor: String,
    pub mou_selesai: String,
    pub mou_warning: bool,
    pub aktif_label: String,
}

#[derive(Template)]
#[template(path = "industri.html")]
pub struct IndustriTemplate {
    pub shell: Shell,
    pub rows: Vec<IndustriItem>,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct SkGroup {
    pub guru_nama: String,
    pub items: Vec<PenugasanView>,
}

#[derive(Template)]
#[template(path = "sk_mengajar.html")]
pub struct SkTemplate {
    pub sekolah: crate::models::Sekolah,
    pub groups: Vec<SkGroup>,
    pub ta_nama: String,
    pub semester: String,
    pub tanggal_cetak: String,
}

#[derive(Clone, Debug)]
pub struct CetakBundle {
    pub siswa: SiswaDetailView,
    pub orang_tua: Vec<OrangTuaView>,
    pub pendidikan: Vec<PendidikanView>,
    pub riwayat: Vec<KelasHistory>,
    pub prestasi: Vec<Prestasi>,
    pub pelanggaran: Vec<Pelanggaran>,
    pub pkl: Vec<Pkl>,
    pub ukk: Vec<Ukk>,
    pub mutasi: Vec<Mutasi>,
    pub kelulusan: Option<Kelulusan>,
}

#[derive(Template)]
#[template(path = "cetak.html")]
pub struct CetakTemplate {
    pub sekolah: crate::models::Sekolah,
    pub bundles: Vec<CetakBundle>,
    pub tanggal_cetak: String,
}

// ---------- Fase 4: PPDB ----------

#[derive(Clone, Debug)]
pub struct PpdbJurusanPublik {
    pub kode: String,
    pub nama: String,
    pub kuota: i64,
    pub sisa: i64,
}

#[derive(Template)]
#[template(path = "ppdb_publik.html")]
pub struct PpdbPublikTemplate {
    pub sekolah: crate::models::Sekolah,
    pub ada_gelombang: bool,
    pub nama_gelombang: String,
    pub info_gelombang: String,
    pub jurusan_rows: Vec<PpdbJurusanPublik>,
}

#[derive(Template)]
#[template(path = "ppdb_daftar.html")]
pub struct PpdbDaftarTemplate {
    pub sekolah: crate::models::Sekolah,
    pub jurusan_options: Vec<Opt>,
    pub gelombang_id: String,
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "ppdb_cek.html")]
pub struct PpdbCekTemplate {
    pub sekolah: crate::models::Sekolah,
    pub ditemukan: bool,
    pub nama: String,
    pub nomor_daftar: String,
    pub status: String,
    pub jalur: String,
    pub jurusan_nama: String,
    pub catatan: String,
    pub fee_status: String,
}

#[derive(Clone, Debug)]
pub struct GelombangView {
    pub id: String,
    pub nama: String,
    pub ta_nama: String,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
    pub aktif_label: String,
}

#[derive(Clone, Debug)]
pub struct FunnelView {
    pub jurusan_nama: String,
    pub kuota: i64,
    pub total: i64,
    pub terverifikasi: i64,
    pub diterima: i64,
    pub daftar_ulang: i64,
    pub sisa: i64,
}

#[derive(Clone, Debug)]
pub struct PendaftarView {
    pub id: String,
    pub nomor_daftar: String,
    pub nama: String,
    pub nisn: String,
    pub jalur: String,
    pub jurusan_nama: String,
    pub status: String,
    pub status_class: String,
    pub created_at: String,
}

#[derive(Template)]
#[template(path = "ppdb_admin.html")]
pub struct PpdbAdminTemplate {
    pub shell: Shell,
    pub gelombang_rows: Vec<GelombangView>,
    pub gelombang_options: Vec<Opt>,
    pub ta_options: Vec<Opt>,
    pub jurusan_options: Vec<Opt>,
    pub funnel: Vec<FunnelView>,
    pub rows: Vec<PendaftarView>,
    pub f_gelombang: String,
    pub f_status: String,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct BerkasView {
    pub id: String,
    pub jenis: String,
    pub nama_asli: String,
    pub ukuran: i64,
}

#[derive(Template)]
#[template(path = "ppdb_detail.html")]
pub struct PpdbDetailTemplate {
    pub shell: Shell,
    pub p: crate::models::PpdbPendaftar,
    pub berkas: Vec<BerkasView>,
    pub can_manage: bool,
    pub can_daftar_ulang: bool,
}

// ---------- Fase 4: Keuangan ----------

#[derive(Clone, Debug)]
pub struct TagihanView {
    pub id: String,
    pub siswa_id: String,
    pub siswa_nama: String,
    pub nomor_induk: String,
    pub pendaftar_nama: String,
    pub jenis_nama: String,
    pub periode: String,
    pub nominal_label: String,
    pub dibayar_label: String,
    pub sisa_label: String,
    pub status: String,
    pub status_class: String,
    pub jatuh_tempo: String,
}

#[derive(Clone, Debug)]
pub struct PembayaranView {
    pub id: String,
    pub tagihan_id: String,
    pub siswa_nama: String,
    pub jenis_nama: String,
    pub jumlah_label: String,
    pub metode: String,
    pub kanal: String,
    pub gateway_ref: String,
    pub bukti_nomor: String,
    pub dibayar_oleh: String,
    pub status: String,
    pub status_class: String,
    pub nomor_kuitansi: String,
    pub dicatat_oleh_nama: String,
    pub created_at: String,
    pub can_verify: bool,
    pub can_refund: bool,
}

#[derive(Template)]
#[template(path = "keuangan_dashboard.html")]
pub struct KeuanganDashboardTemplate {
    pub shell: Shell,
    pub total_tagihan: i64,
    pub belum_lunas: i64,
    pub tunggakan_label: String,
    pub diterima_bulan_label: String,
    pub menunggu: Vec<PembayaranView>,
    pub per_jenis: Vec<StatItem>,
}

#[derive(Clone, Debug)]
pub struct JenisView {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub nominal_label: String,
    pub frekuensi: String,
    pub konteks: String,
    pub aktif_label: String,
}

#[derive(Template)]
#[template(path = "keuangan_jenis.html")]
pub struct KeuanganJenisTemplate {
    pub shell: Shell,
    pub rows: Vec<JenisView>,
    pub ta_options: Vec<Opt>,
    pub can_manage: bool,
}

#[derive(Template)]
#[template(path = "keuangan_tagihan.html")]
pub struct KeuanganTagihanTemplate {
    pub shell: Shell,
    pub rows: Vec<TagihanView>,
    pub siswa_options: Vec<Opt>,
    pub jenis_options: Vec<Opt>,
    pub jurusan_options: Vec<Opt>,
    pub can_manage: bool,
    pub f_status: String,
    pub q: String,
}

#[derive(Template)]
#[template(path = "keuangan_pembayaran.html")]
pub struct KeuanganPembayaranTemplate {
    pub shell: Shell,
    pub rows: Vec<PembayaranView>,
    pub f_status: String,
}

#[derive(Template)]
#[template(path = "kuitansi.html")]
pub struct KuitansiTemplate {
    pub sekolah: crate::models::Sekolah,
    pub p: PembayaranView,
    pub jenis_nama: String,
    pub periode: String,
    pub tanggal_cetak: String,
}

// ---------- Fase 5: Portal ----------

#[derive(Clone, Debug)]
pub struct LowonganView {
    pub id: String,
    pub judul: String,
    pub perusahaan: String,
    pub deskripsi: String,
    pub kontak: String,
    pub batas_akhir: String,
}

#[derive(Clone, Debug)]
pub struct TracerView {
    pub status_terakhir: String,
    pub institusi: String,
    pub penghasilan: String,
    pub tanggal: String,
}

#[derive(Template)]
#[template(path = "portal_siswa.html")]
pub struct PortalSiswaTemplate {
    pub shell: Shell,
    pub siswa: SiswaDetailView,
    pub is_alumni: bool,
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub nilai_rows: Vec<NilaiView>,
    pub jadwal_hari_ini: Vec<MengajarItem>,
    pub tagihan_rows: Vec<TagihanView>,
    pub pkl_rows: Vec<crate::models::Pkl>,
    pub lowongan: Vec<LowonganView>,
    pub tracer_riwayat: Vec<TracerView>,
}

#[derive(Clone, Debug)]
pub struct AnakCard {
    pub siswa_id: String,
    pub nama: String,
    pub nomor_induk: String,
    pub rombel_nama: String,
    pub tingkat_label: String,
    pub status: String,
    pub rata_label: String,
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub ada_tunggakan: bool,
}

#[derive(Template)]
#[template(path = "ortu_dashboard.html")]
pub struct OrtuDashboardTemplate {
    pub shell: Shell,
    pub anak: Vec<AnakCard>,
}

#[derive(Template)]
#[template(path = "ortu_detail.html")]
pub struct OrtuDetailTemplate {
    pub shell: Shell,
    pub siswa: SiswaDetailView,
    pub nilai_rows: Vec<NilaiView>,
    pub hadir: i64,
    pub izin: i64,
    pub sakit: i64,
    pub alpa: i64,
    pub tagihan_rows: Vec<TagihanView>,
    pub jadwal_rows: Vec<JadwalItemView>,
}

#[derive(Clone, Debug)]
pub struct PlacementView {
    pub pkl_id: String,
    pub siswa_id: String,
    pub siswa_nama: String,
    pub kelas_label: String,
    pub periode: String,
    pub nilai: String,
}

#[derive(Template)]
#[template(path = "industri_portal.html")]
pub struct IndustriPortalTemplate {
    pub shell: Shell,
    pub industri_nama: String,
    pub mou_selesai: String,
    pub mou_warning: bool,
    pub placements: Vec<PlacementView>,
    pub jurnal_pending: Vec<crate::models::JurnalPkl>,
}

#[derive(Clone, Debug)]
pub struct LamaranView {
    pub lowongan_judul: String,
    pub siswa_nama: String,
    pub nomor_induk: String,
    pub catatan: String,
    pub tanggal: String,
}

#[derive(Template)]
#[template(path = "bkk.html")]
pub struct BkkTemplate {
    pub shell: Shell,
    pub lowongan: Vec<LowonganView>,
    pub pelamar: Vec<LamaranView>,
    pub can_manage: bool,
}

#[derive(Clone, Debug)]
pub struct TracerAdminRow {
    pub nama_siswa: String,
    pub nomor_induk: String,
    pub status_terakhir: String,
    pub institusi: String,
    pub penghasilan: String,
    pub tanggal: String,
}

#[derive(Template)]
#[template(path = "tracer_admin.html")]
pub struct TracerAdminTemplate {
    pub shell: Shell,
    pub rows: Vec<TracerAdminRow>,
}
