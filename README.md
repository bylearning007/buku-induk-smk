# Buku Induk Siswa SMK — Fase 1

Aplikasi web pengelolaan **Buku Induk Siswa SMK** yang responsif dan dinamis:
biodata siswa, orang tua/wali, pendidikan sebelumnya, riwayat kelas (linimasa),
prestasi, pelanggaran, PKL, UKK/sertifikasi, mutasi, kelulusan, arsip dokumen
digital, master data (tahun ajaran, jurusan, rombel), manajemen pengguna/RBAC,
audit log, dashboard statistik, dan **cetak buku induk resmi A4** per siswa
maupun per angkatan.

## Stack

| Komponen | Teknologi |
|---|---|
| Backend | Rust, Axum 0.8, Tokio |
| Database | SQL portabel SQLx — **SQLite** (lokal) / **PostgreSQL 16** (Docker/VPS) |
| Tampilan | Askama SSR + CSS custom responsif (print-ready A4) |
| API | REST JSON `/api/siswa` (siap dipakai frontend Leptos pada fase berikutnya) |
| Keamanan | Password Argon2, session cookie httpOnly, RBAC per peran, audit trail |

> **Catatan arsitektur Fase 1:** UI saat ini *server-rendered* (Askama) agar
> aplikasi langsung dapat berjalan dan diverifikasi di lingkungan tanpa target
> WASM. Seluruh logika ada di handler/API JSON sehingga migrasi frontend ke
> **Leptos (hidrasi WASM)** pada fase lanjutan tidak mengubah backend.
> Skema database sejak awal disiapkan historis/temporal (`siswa_kelas_history`,
> `notifications`, `approval_requests`, `jobs`, `import_batches`, `sekolah_id`
> di semua tabel utama) untuk Fase 2–5 tanpa rombak besar.

## Menjalankan secara lokal (tanpa Docker)

Prasyarat: Rust (`cargo`) terpasang.

```bash
cd buku-induk-smk
cargo run --release        # atau: cargo run
# Buka http://localhost:8080
```

Pengaturan melalui environment variable (lihat `.env.example`):

```bash
DATABASE_URL=sqlite://data/app.db?mode=rwc   # default
PORT=8080                                    # default
SEED_DEMO=true                               # buat siswa demo saat pertama jalan
```

## Menjalankan dengan Docker + PostgreSQL (produksi)

```bash
POSTGRES_PASSWORD=passwordkuat docker compose up -d --build
# Buka http://localhost:8080
```

## Optimasi Smartphone (PWA & Build Release)

Untuk penggunaan di smartphone, sebaiknya build dalam mode **release** agar binary lebih kecil dan cepat:

```bash
cargo build --release
# Binary di: target/release/buku-induk-smk
```

Aplikasi sudah mendukung **PWA (Progressive Web App)**:
- Bisa diinstal ke layar utama smartphone (Add to Home Screen)
- Service worker untuk caching aset statis
- Responsif dengan navigasi sidebar bergulir (hamburger menu) di layar lebar kecil
- Touch target minimal 44px untuk layar sentuh
- Font size input minimal 16px agar tidak zoom otomatis di iOS

## Struktur Proyek

```
src/
  main.rs        router Axum + bootstrap
  db.rs          koneksi dual-dialect (SQLite/PostgreSQL), skema, audit
  models.rs      model data + validasi NISN/tanggal
  auth.rs        Argon2, sesi, middleware RBAC
  totp.rs        verifikasi 2FA (RFC 6238)
  views.rs       struktur template Askama
  seed.rs        data awal & siswa demo
  handlers/      halaman, siswa, master, pengguna, api, dan modul fase 2-5
templates/       seluruh tampilan HTML (Askama)
static/app.css   CSS responsif + print A4
migrations/      skema SQL portabel SQLite/PostgreSQL
```

## Akun awal (WAJIB diganti setelah login pertama)

| Peran | Username | Password |
|---|---|---|
| Tata Usaha | `admin` | `admin123` |
| Kepala Sekolah | `kepsek` | `kepsek123` |
| Wakasek Kesiswaan | `wakasis` | `wakasis123` |
| Wali Kelas | `wali` | `wali123` |
| Guru BK | `bk` | `bk123` |
| Operator | `operator` | `operator123` |

Data awal berisi sekolah contoh "SMK Nusantara", tahun ajaran 2024/2025 &
2025/2026 (aktif), 6 jurusan, 5 rombel, dan — bila `SEED_DEMO=true` — 3 siswa
contoh. Untuk instalasi resmi gunakan `SEED_DEMO=false` dan sesuaikan nama
sekolah/master data dari menu **Master Data**.

## Peran & hak akses (Fase 1)

- **TU**: kelola penuh buku induk, master data, pengguna, audit; buka kunci arsip.
- **Kepala Sekolah**: lihat semua, cetak, audit; buka kunci arsip.
- **Wakasek**: lihat semua; kelola PKL/UKK/mutasi.
- **Wali Kelas**: hanya melihat siswa rombelnya (ditetapkan dari menu Pengguna).
- **Guru BK**: lihat semua; kelola prestasi & pelanggaran.
- **Operator**: lihat semua; kelola master data; kelola arsip dokumen.

Aturan buku induk profesional yang diterapkan:

- Nomor Induk unik per sekolah (format `TAHUN/KODEJURUSAN/URUT` otomatis atau manual), NISN 10 digit tervalidasi dan unik.
- Buku induk **tidak pernah dihapus**; siswa hanya berubah status
  (`Aktif` → `Lulus` / `Mutasi Keluar`) dan terkunci sebagai arsip.
  Pembukaan kunci oleh TU/Kepsek tercatat di audit log.
- NIK orang tua tersamar (masking) untuk peran selain TU/Kepsek.
- Semua perubahan penting tercatat di **Audit Log**.

## Fitur Fase 2

- **Portal Wali Kelas** (`/kelas-saya`): hanya rombelnya; catatan wali kelas per
  semester dari halaman buku induk siswa.
- **Portal Guru BK** (`/bk`): dashboard risiko (poin pelanggaran ≥ 20, siswa
  tanpa arsip dokumen) dan **catatan konseling rahasia** — hanya BK + Kepala
  Sekolah yang dapat membaca (TU tidak melihatnya).
- **Pusat Persetujuan** (`/persetujuan`): pengajuan TU disetujui/ditolak Kepala
  Sekolah (tidak bisa menyetujui pengajuan sendiri) — untuk kenaikan kelas
  massal dan buka kunci arsip.
- **Kenaikan kelas massal** (`/tahun-ajaran-baru`): buat tahun ajaran baru +
  salin rombel (X→XI→XII), pratinjau Naik/Tinggal/Lulus per siswa, ajukan →
  disetujui Kepsek → riwayat kelas & status siswa diperbarui. Termasuk
  **pindah rombel manual** per siswa dari halaman detail.
- **Import Dapodik/Excel** (`/import`): CSV/XLSX dengan **pratinjau validasi**
  (dry-run), sinkronisasi per NISN (update, bukan duplikat), template CSV,
  ekspor CSV, dan **ZIP cetak massal** per angkatan.
- **Notifikasi in-app** (`/notifikasi`): siswa baru, poin pelanggaran tinggi,
  PKL belum dinilai, pengajuan persetujuan, hasil import & backup.
- **Backup & monitoring** (`/backup`): buat/unduh cadangan (SQLite `VACUUM
  INTO` / PostgreSQL `pg_dump`), statistik sistem.
- **2FA TOTP** (Profil): aktivasi dengan aplikasi autentikasi (Google
  Authenticator dsb.), anti-replay, jendela ±1 periode.
- **PWA dasar**: manifest + service worker (dapat dipasang di HP).

Pengujian E2E tersedia sebagai skrip yang dapat dijalankan ulang:

```bash
cargo run &                           # terminal 1 (server di :8080)
python3 scripts/smoke_test.py         # Fase 1 (16 pemeriksaan)
python3 scripts/smoke_test_fase2.py   # Fase 2 (36 pemeriksaan)
```

## Fitur Fase 3 (Akademik Terintegrasi)

- **Data Guru/GTK** (`/guru`): NIP, NUPTK, status kepegawaian (PNS/PPPK/GTY/
  Honorer), jabatan, bidang keahlian, sertifikat pendidik; dapat ditautkan ke
  akun pengguna berperan **Guru Mapel**.
- **Riwayat Guru Pengampu**: penugasan mengajar per TA/semester
  (guru × mapel × rombel × JP × nomor SK), **beban mengajar** per semester
  (peringatan > 40 JP), riwayat peran lain (wali kelas, guru PA, pembimbing
  PKL, penguji UKK, kaprog), jadwal mengajar semester berjalan, dan cetak
  massal **SK Pembagian Tugas** (`/guru/sk`).
- **Kurikulum & Jadwal** (`/kurikulum`, `/jadwal`): struktur mapel per
  jurusan/tingkat (Merdeka/K13, kelompok A/B/C/Projek), jadwal rombel×hari×JP×
  mapel×guru×ruang dengan **deteksi konflik** guru/rombel/ruang, serta
  pencatatan **guru pengganti** (pengampu terjadwal vs aktual tetap terpisah).
  Mata pelajaran bawaan dibuat otomatis saat pertama jalan.
- **Absensi** (`/absensi`, `/mengajar`): presensi harian oleh wali/TU/piket dan
  **per JP oleh guru pengampu** dari Portal Mengajar Saya (jadwal hari ini).
  Alpa berulang (≥3/bulan) memberi notifikasi ke BK.
- **E-Rapor** (`/rapor`): guru hanya dapat menginput nilai sesuai
  **penugasannya** (komponen Formatif/Sumatif/PTS/PAS/Remedial/Projek-P5/PKL/
  UKK, predikat otomatis). Wali kelas/TU **mengunci & menerbitkan** rapor per
  rombel — tersimpan snapshot rekap nilai, kehadiran, catatan wali, dan
  **snapshot rombel** (pengampu + ringkasan kelas). Nilai terkunci hanya dapat
  diubah TU/Kepsek **disertai alasan** dan tercatat di log perubahan nilai.
  Tersedia cetak rapor (final/draft), **transkrip nilai**, dan ekspor CSV
  e-Rapor.
- **PKL Lengkap**: master **mitra industri** (`/industri`) dengan peringatan
  MoU ≤90 hari, tautan industri pada data PKL, dan **jurnal harian PKL**
  yang disetujui guru pembimbing dari halaman detail siswa.

```bash
python3 scripts/smoke_test_fase3.py   # Fase 3 (27 pemeriksaan; jalankan pada DB segar)
```

## Fitur Fase 4 (PPDB & Keuangan)

- **PPDB Online Publik** (`/ppdb`): landing dengan kuota per jurusan, formulir
  pendaftaran (jalur Reguler/Prestasi/Afirmasi, pilihan jurusan, unggah berkas
  PDF/JPG/PNG), nomor pendaftaran + token untuk **cek status mandiri**
  (`/ppdb/cek`). NISN duplikat (antar-pendaftar / sudah menjadi siswa) ditolak.
- **Admin PPDB** (`/ppdb-admin`): gelombang (terikat tahun ajaran tujuan),
  kuota per jurusan/jalur, **funnel pendaftar** (kuota vs terverifikasi/
  diterima/daftar ulang), verifikasi berkas → penerimaan dengan
  **penegakan kuota** → **daftar ulang** yang otomatis membentuk Buku Induk
  (nomor induk diterbitkan, rombel X tujuan, riwayat kelas, orang tua,
  pendidikan asal) tanpa input ulang. Berkas pendaftaran dapat diunduh panitia.
- **Keuangan** (`/keuangan`, peran **Bendahara**): jenis tagihan
  berkala/daftar-ulang/pendaftaran, tagihan **manual & massal** (deduplikasi
  jenis+periode), pembayaran **tunai/transfer** dengan **verifikasi
  terpisah** (pencatat ≠ verifier), **gateway VA/QRIS** melalui webhook
  bertanda tangan HMAC (`PAYMENT_WEBHOOK_SECRET`, `POST /webhook/pembayaran/{provider}`),
  **kuitansi bernomor**, refund oleh Kepala Sekolah, dashboard penerimaan &
  tunggakan, ekspor CSV. Tagihan pendaftaran PPDB terbit otomatis; tagihan
  daftar ulang terbit saat daftar ulang. Bagian Keuangan di halaman siswa
  menampilkan nominal hanya untuk TU/Bendahara/Kepsek (wali kelas hanya
  penanda tunggakan).

```bash
PAYMENT_WEBHOOK_SECRET=testsecret cargo run &   # server uji webhook
python3 scripts/smoke_test_fase4.py             # Fase 4 (jalankan pada DB segar)
```

## Struktur proyek

```
src/
  main.rs        router Axum + bootstrap
  db.rs          koneksi dual-dialect (SQLite/PostgreSQL), skema, audit
  models.rs      model data + validasi NISN/tanggal
  auth.rs        Argon2, sesi, middleware RBAC
  views.rs       struktur template Askama
  seed.rs        data awal & siswa demo
  totp.rs        TOTP RFC 6238 (2FA) murni Rust
  handlers/      pages, siswa, master, pengguna, api,
                 wali_bk, persetujuan, import_data, notifikasi, backup, tfa,
                 guru, kurikulum, jadwal, absensi, rapor, industri,
                 ppdb, keuangan
templates/       seluruh tampilan HTML (Askama)
static/app.css   CSS responsif + print A4
migrations/      skema SQL portabel SQLite/PostgreSQL
```

## Verifikasi cepat

```bash
cargo test            # unit test (placeholder SQL, argon2, validasi)
curl -s localhost:8080/healthz
```
