CREATE TABLE IF NOT EXISTS sekolah (
  id TEXT PRIMARY KEY,
  nama TEXT NOT NULL,
  npsn TEXT,
  alamat TEXT,
  kepala_nama TEXT,
  kepala_nip TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  nama TEXT NOT NULL,
  username TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  role TEXT NOT NULL,
  aktif BIGINT NOT NULL DEFAULT 1,
  rombel_id TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS sessions (
  token TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id),
  sekolah_id TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS tahun_ajaran (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  nama TEXT NOT NULL,
  aktif BIGINT NOT NULL DEFAULT 0,
  tanggal_mulai TEXT,
  tanggal_selesai TEXT
);
CREATE TABLE IF NOT EXISTS jurusan (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  kode TEXT NOT NULL,
  nama TEXT NOT NULL,
  kaprog_nama TEXT,
  UNIQUE (sekolah_id, kode)
);
CREATE TABLE IF NOT EXISTS rombel (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  tahun_ajaran_id TEXT NOT NULL REFERENCES tahun_ajaran(id),
  jurusan_id TEXT NOT NULL REFERENCES jurusan(id),
  nama TEXT NOT NULL,
  tingkat BIGINT NOT NULL,
  wali_nama TEXT,
  wali_user_id TEXT,
  ruang TEXT
);
CREATE TABLE IF NOT EXISTS siswa (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  nomor_induk TEXT NOT NULL,
  nis TEXT,
  nisn TEXT,
  nama TEXT NOT NULL,
  tempat_lahir TEXT,
  tanggal_lahir TEXT,
  jenis_kelamin TEXT,
  agama TEXT,
  alamat TEXT,
  telepon TEXT,
  email TEXT,
  gol_darah TEXT,
  tinggi_badan BIGINT,
  berat_badan BIGINT,
  keterangan_kesehatan TEXT,
  bahasa_rumah TEXT,
  anak_ke BIGINT,
  jumlah_saudara BIGINT,
  status_awal TEXT,
  tanggal_masuk TEXT,
  tahun_masuk BIGINT,
  asal_sekolah TEXT,
  asal_alamat TEXT,
  tahun_lulus_asal BIGINT,
  ijazah_asal_nomor TEXT,
  rombel_id TEXT REFERENCES rombel(id),
  jurusan_id TEXT REFERENCES jurusan(id),
  tingkat BIGINT,
  status TEXT NOT NULL DEFAULT 'Aktif',
  created_at TEXT,
  updated_at TEXT,
  UNIQUE (sekolah_id, nomor_induk),
  UNIQUE (sekolah_id, nisn)
);
CREATE TABLE IF NOT EXISTS orang_tua (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  hubungan TEXT NOT NULL,
  nama TEXT,
  nik TEXT,
  pendidikan TEXT,
  pekerjaan TEXT,
  penghasilan TEXT,
  agama TEXT,
  alamat TEXT,
  telepon TEXT,
  keterangan TEXT
);
CREATE TABLE IF NOT EXISTS pendidikan_sebelumnya (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  jenjang TEXT,
  nama_sekolah TEXT,
  alamat TEXT,
  tahun_lulus BIGINT,
  nomor_ijazah TEXT
);
CREATE TABLE IF NOT EXISTS siswa_kelas_history (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT,
  rombel_id TEXT,
  jurusan_id TEXT,
  tingkat BIGINT,
  wali_nama TEXT,
  status TEXT,
  catatan TEXT,
  berlaku_dari TEXT,
  berlaku_sampai TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS prestasi (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tanggal TEXT,
  nama TEXT,
  tingkat TEXT,
  penyelenggara TEXT,
  keterangan TEXT
);
CREATE TABLE IF NOT EXISTS pelanggaran (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tanggal TEXT,
  jenis TEXT,
  keterangan TEXT,
  sanksi TEXT,
  poin BIGINT,
  dilaporkan_oleh TEXT
);
CREATE TABLE IF NOT EXISTS pkl (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  industri TEXT,
  alamat_industri TEXT,
  pembimbing_industri TEXT,
  guru_pembimbing TEXT,
  mulai TEXT,
  selesai TEXT,
  nilai TEXT,
  keterangan TEXT
);
CREATE TABLE IF NOT EXISTS ukk (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  skema TEXT,
  lsp TEXT,
  tanggal TEXT,
  hasil TEXT,
  nomor_sertifikat TEXT,
  nilai TEXT
);
CREATE TABLE IF NOT EXISTS mutasi (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  jenis TEXT NOT NULL,
  tanggal TEXT,
  sekolah_lawan TEXT,
  alasan TEXT,
  nomor_surat TEXT,
  keterangan TEXT
);
CREATE TABLE IF NOT EXISTS kelulusan (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tahun BIGINT,
  tanggal_lulus TEXT,
  nomor_ijazah TEXT,
  nomor_transkrip TEXT,
  predikat TEXT,
  tindak_lanjut TEXT
);
CREATE TABLE IF NOT EXISTS dokumen (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  sekolah_id TEXT NOT NULL,
  jenis TEXT,
  nama_asli TEXT,
  nama_file TEXT,
  mime TEXT,
  ukuran BIGINT,
  uploaded_by TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS audit_log (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  user_id TEXT,
  nama_user TEXT,
  aksi TEXT,
  entitas TEXT,
  entitas_id TEXT,
  detail TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS notifications (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  user_id TEXT,
  judul TEXT,
  pesan TEXT,
  dibaca BIGINT NOT NULL DEFAULT 0,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS approval_requests (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  diajukan_oleh TEXT,
  jenis TEXT,
  entitas TEXT,
  entitas_id TEXT,
  detail TEXT,
  status TEXT NOT NULL DEFAULT 'menunggu',
  disetujui_oleh TEXT,
  created_at TEXT,
  updated_at TEXT
);
CREATE TABLE IF NOT EXISTS jobs (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  jenis TEXT,
  payload TEXT,
  status TEXT NOT NULL DEFAULT 'menunggu',
  created_at TEXT,
  updated_at TEXT
);
CREATE TABLE IF NOT EXISTS import_batches (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  nama_file TEXT,
  total_baris BIGINT,
  berhasil BIGINT,
  gagal BIGINT,
  status TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS catatan_wali (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT,
  semester TEXT,
  tanggal TEXT,
  catatan TEXT,
  oleh_user_id TEXT,
  oleh_nama TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS catatan_bk (
  id TEXT PRIMARY KEY,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  sekolah_id TEXT NOT NULL,
  tanggal TEXT,
  kategori TEXT,
  catatan TEXT,
  oleh_user_id TEXT,
  oleh_nama TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS guru (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  user_id TEXT,
  nama TEXT NOT NULL,
  nip TEXT,
  nuptk TEXT,
  jenis_kelamin TEXT,
  agama TEXT,
  alamat TEXT,
  telepon TEXT,
  email TEXT,
  status_kepegawaian TEXT,
  jabatan TEXT,
  bidang_keahlian TEXT,
  sertifikat_no TEXT,
  sertifikat_mapel TEXT,
  aktif BIGINT NOT NULL DEFAULT 1,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS mapel (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL REFERENCES sekolah(id),
  kode TEXT,
  nama TEXT NOT NULL,
  kelompok TEXT,
  kurikulum TEXT,
  fase TEXT,
  jurusan_id TEXT REFERENCES jurusan(id),
  tingkat BIGINT,
  UNIQUE (sekolah_id, kode, nama)
);
CREATE TABLE IF NOT EXISTS penugasan_mengajar (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT REFERENCES tahun_ajaran(id),
  semester TEXT,
  guru_id TEXT NOT NULL REFERENCES guru(id),
  mapel_id TEXT NOT NULL REFERENCES mapel(id),
  rombel_id TEXT NOT NULL REFERENCES rombel(id),
  jp_per_minggu BIGINT NOT NULL DEFAULT 0,
  sk_nomor TEXT,
  keterangan TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS peran_guru (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT,
  semester TEXT,
  guru_id TEXT NOT NULL REFERENCES guru(id),
  peran TEXT NOT NULL,
  rombel_id TEXT,
  keterangan TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS jadwal_pelajaran (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT REFERENCES tahun_ajaran(id),
  semester TEXT,
  rombel_id TEXT NOT NULL REFERENCES rombel(id),
  hari BIGINT NOT NULL,
  jp_mulai BIGINT NOT NULL,
  jp_selesai BIGINT NOT NULL,
  mapel_id TEXT NOT NULL REFERENCES mapel(id),
  guru_id TEXT NOT NULL REFERENCES guru(id),
  ruang TEXT,
  keterangan TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS guru_pengganti_log (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  jadwal_id TEXT NOT NULL REFERENCES jadwal_pelajaran(id),
  tanggal TEXT,
  guru_asli_id TEXT,
  guru_pengganti_id TEXT,
  keterangan TEXT,
  oleh_nama TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS absensi (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  rombel_id TEXT,
  tahun_ajaran_id TEXT,
  semester TEXT,
  tanggal TEXT NOT NULL,
  status TEXT NOT NULL,
  keterangan TEXT,
  sumber TEXT NOT NULL DEFAULT 'Harian',
  jadwal_id TEXT,
  guru_id TEXT,
  dicatat_oleh_user TEXT,
  dicatat_oleh_nama TEXT,
  created_at TEXT,
  updated_at TEXT
);
CREATE TABLE IF NOT EXISTS nilai (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tahun_ajaran_id TEXT,
  semester TEXT,
  mapel_id TEXT NOT NULL REFERENCES mapel(id),
  guru_id TEXT,
  komponen TEXT,
  nilai_x100 BIGINT NOT NULL,
  predikat TEXT,
  deskripsi TEXT,
  dicatat_oleh_user TEXT,
  dicatat_oleh_nama TEXT,
  created_at TEXT,
  updated_at TEXT
);
CREATE TABLE IF NOT EXISTS perubahan_nilai_log (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT,
  nilai_id TEXT,
  siswa_id TEXT,
  diubah_oleh TEXT,
  nilai_lama BIGINT,
  nilai_baru BIGINT,
  alasan TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS kunci_rapor (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  tahun_ajaran_id TEXT NOT NULL,
  semester TEXT NOT NULL,
  rombel_id TEXT NOT NULL,
  dikunci_oleh TEXT,
  dikunci_nama TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS rekap_semester (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tahun_ajaran_id TEXT,
  semester TEXT,
  rata_rata_x100 BIGINT,
  hadir BIGINT,
  izin BIGINT,
  sakit BIGINT,
  alpa BIGINT,
  predikat_sikap TEXT,
  catatan_wali TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS industri_pkl (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  nama TEXT NOT NULL,
  alamat TEXT,
  kontak TEXT,
  penanggung_jawab TEXT,
  mou_nomor TEXT,
  mou_mulai TEXT,
  mou_selesai TEXT,
  aktif BIGINT NOT NULL DEFAULT 1,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS jurnal_pkl (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  pkl_id TEXT NOT NULL REFERENCES pkl(id),
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  tanggal TEXT,
  kegiatan TEXT,
  jam_mulai TEXT,
  jam_selesai TEXT,
  disetujui BIGINT NOT NULL DEFAULT 0,
  komentar_guru TEXT,
  dibuat_oleh TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS rombel_snapshot (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  rombel_id TEXT NOT NULL,
  tahun_ajaran_id TEXT,
  semester TEXT,
  data_json TEXT,
  dibuat_oleh TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS ppdb_gelombang (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  nama TEXT NOT NULL,
  tahun_ajaran_id TEXT,
  tanggal_mulai TEXT,
  tanggal_selesai TEXT,
  aktif BIGINT NOT NULL DEFAULT 1,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS ppdb_kuota (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  gelombang_id TEXT NOT NULL REFERENCES ppdb_gelombang(id),
  jurusan_id TEXT NOT NULL REFERENCES jurusan(id),
  jalur TEXT NOT NULL,
  kuota BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS ppdb_pendaftar (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  gelombang_id TEXT NOT NULL REFERENCES ppdb_gelombang(id),
  nomor_daftar TEXT NOT NULL,
  token_cek TEXT,
  jalur TEXT,
  jurusan_id TEXT REFERENCES jurusan(id),
  nama TEXT NOT NULL,
  nisn TEXT,
  nik TEXT,
  tempat_lahir TEXT,
  tanggal_lahir TEXT,
  jenis_kelamin TEXT,
  agama TEXT,
  alamat TEXT,
  telepon TEXT,
  email TEXT,
  asal_sekolah TEXT,
  nama_ayah TEXT,
  nama_ibu TEXT,
  nilai_seleksi TEXT,
  status TEXT NOT NULL DEFAULT 'Menunggu Verifikasi',
  catatan TEXT,
  siswa_id TEXT,
  created_at TEXT,
  updated_at TEXT,
  UNIQUE (gelombang_id, nomor_daftar)
);
CREATE TABLE IF NOT EXISTS ppdb_berkas (
  id TEXT PRIMARY KEY,
  pendaftar_id TEXT NOT NULL REFERENCES ppdb_pendaftar(id),
  jenis TEXT,
  nama_asli TEXT,
  nama_file TEXT,
  mime TEXT,
  ukuran BIGINT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS jenis_tagihan (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  kode TEXT,
  nama TEXT NOT NULL,
  nominal BIGINT NOT NULL DEFAULT 0,
  frekuensi TEXT,
  konteks TEXT,
  tahun_ajaran_id TEXT,
  aktif BIGINT NOT NULL DEFAULT 1,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS tagihan (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  siswa_id TEXT REFERENCES siswa(id),
  pendaftar_id TEXT REFERENCES ppdb_pendaftar(id),
  jenis_tagihan_id TEXT NOT NULL REFERENCES jenis_tagihan(id),
  tahun_ajaran_id TEXT,
  periode TEXT,
  nominal BIGINT NOT NULL DEFAULT 0,
  terbit_dari TEXT,
  status TEXT NOT NULL DEFAULT 'Belum Lunas',
  jatuh_tempo TEXT,
  created_by TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS pembayaran (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  tagihan_id TEXT NOT NULL REFERENCES tagihan(id),
  jumlah BIGINT NOT NULL DEFAULT 0,
  metode TEXT,
  kanal TEXT NOT NULL DEFAULT 'manual',
  gateway_ref TEXT,
  bukti_nomor TEXT,
  dibayar_oleh TEXT,
  keterangan TEXT,
  status TEXT NOT NULL DEFAULT 'Menunggu Verifikasi',
  nomor_kuitansi TEXT,
  dicatat_oleh_user TEXT,
  dicatat_oleh_nama TEXT,
  diverifikasi_oleh TEXT,
  created_at TEXT,
  verified_at TEXT
);
CREATE TABLE IF NOT EXISTS relasi_orang_tua (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  created_at TEXT,
  UNIQUE (user_id, siswa_id)
);
CREATE TABLE IF NOT EXISTS tracer_study (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  user_id TEXT,
  tanggal TEXT,
  status_terakhir TEXT,
  institusi TEXT,
  penghasilan TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS lowongan_bkk (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  judul TEXT NOT NULL,
  perusahaan TEXT,
  deskripsi TEXT,
  kontak TEXT,
  batas_akhir TEXT,
  aktif BIGINT NOT NULL DEFAULT 1,
  dibuat_oleh TEXT,
  created_at TEXT
);
CREATE TABLE IF NOT EXISTS lamaran_bkk (
  id TEXT PRIMARY KEY,
  sekolah_id TEXT NOT NULL,
  lowongan_id TEXT NOT NULL REFERENCES lowongan_bkk(id),
  siswa_id TEXT NOT NULL REFERENCES siswa(id),
  catatan TEXT,
  tanggal TEXT,
  created_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_siswa_sekolah_status ON siswa(sekolah_id, status);
CREATE INDEX IF NOT EXISTS idx_siswa_nisn ON siswa(nisn);
CREATE INDEX IF NOT EXISTS idx_history_siswa ON siswa_kelas_history(siswa_id);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_log(created_at);
CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);
