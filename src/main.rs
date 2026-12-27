mod auth;
mod db;
mod handlers;
mod models;
mod seed;
mod totp;
mod views;

use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use db::Db;
use std::error::Error;
use std::sync::Arc;

pub struct AppState {
    pub db: Db,
    pub upload_dir: String,
    pub backup_dir: String,
    pub database_url: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://data/app.db?mode=rwc".to_string());
    let upload_dir = std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "uploads".to_string());
    let backup_dir = std::env::var("BACKUP_DIR").unwrap_or_else(|_| "backups".to_string());
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".to_string());

    tokio::fs::create_dir_all(&upload_dir).await?;
    tokio::fs::create_dir_all(&backup_dir).await?;
    let db = Db::connect(&database_url).await?;
    eprintln!(
        "[startup] Database terhubung ({})",
        if db.sqlite { "SQLite" } else { "PostgreSQL" }
    );
    db.init_schema().await?;
    seed::seed_initial(&db)
        .await
        .map_err(|e| -> Box<dyn Error> { e.to_string().into() })?;
    seed::ensure_fase3_reference(&db)
        .await
        .map_err(|e| -> Box<dyn Error> { e.to_string().into() })?;
    seed::ensure_fase4_reference(&db)
        .await
        .map_err(|e| -> Box<dyn Error> { e.to_string().into() })?;

    let state = Arc::new(AppState {
        db,
        upload_dir,
        backup_dir,
        database_url: database_url.clone(),
    });

    let protected = Router::new()
        .route("/dashboard", get(handlers::pages::dashboard))
        .route(
            "/siswa",
            get(handlers::siswa::list).post(handlers::siswa::create),
        )
        .route("/siswa/baru", get(handlers::siswa::form_create))
        .route("/siswa/{id}", get(handlers::siswa::detail))
        .route("/siswa/{id}/edit", get(handlers::siswa::form_edit))
        .route("/siswa/{id}/ubah", post(handlers::siswa::update))
        .route("/siswa/{id}/buka-kunci", post(handlers::siswa::unlock))
        .route("/siswa/{id}/orangtua", post(handlers::siswa::add_orangtua))
        .route("/orangtua/{id}/ubah", post(handlers::siswa::update_orangtua))
        .route("/orangtua/{id}/hapus", post(handlers::siswa::delete_orangtua))
        .route(
            "/siswa/{id}/pendidikan",
            post(handlers::siswa::add_pendidikan),
        )
        .route(
            "/pendidikan/{id}/ubah",
            post(handlers::siswa::update_pendidikan),
        )
        .route(
            "/pendidikan/{id}/hapus",
            post(handlers::siswa::delete_pendidikan),
        )
        .route("/siswa/{id}/prestasi", post(handlers::siswa::add_prestasi))
        .route(
            "/prestasi/{id}/hapus",
            post(handlers::siswa::delete_prestasi),
        )
        .route(
            "/siswa/{id}/pelanggaran",
            post(handlers::siswa::add_pelanggaran),
        )
        .route(
            "/pelanggaran/{id}/hapus",
            post(handlers::siswa::delete_pelanggaran),
        )
        .route("/siswa/{id}/pkl", post(handlers::siswa::add_pkl))
        .route("/pkl/{id}/hapus", post(handlers::siswa::delete_pkl))
        .route("/siswa/{id}/ukk", post(handlers::siswa::add_ukk))
        .route("/ukk/{id}/hapus", post(handlers::siswa::delete_ukk))
        .route("/siswa/{id}/mutasi", post(handlers::siswa::add_mutasi))
        .route(
            "/siswa/{id}/kelulusan",
            post(handlers::siswa::add_kelulusan),
        )
        .route(
            "/siswa/{id}/dokumen",
            post(handlers::siswa::upload_dokumen),
        )
        .route(
            "/dokumen/{id}/file",
            get(handlers::siswa::download_dokumen),
        )
        .route(
            "/dokumen/{id}/hapus",
            post(handlers::siswa::delete_dokumen),
        )
        .route(
            "/cetak/buku-induk/{id}",
            get(handlers::siswa::cetak_single),
        )
        .route("/cetak/angkatan", get(handlers::siswa::cetak_angkatan))
        .route("/master", get(handlers::master::page))
        .route(
            "/master/tahun-ajaran",
            post(handlers::master::add_tahun_ajaran),
        )
        .route(
            "/master/tahun-ajaran/{id}/aktifkan",
            post(handlers::master::aktifkan_tahun_ajaran),
        )
        .route("/master/jurusan", post(handlers::master::add_jurusan))
        .route("/master/rombel", post(handlers::master::add_rombel))
        .route(
            "/pengguna",
            get(handlers::pengguna::page).post(handlers::pengguna::create),
        )
        .route(
            "/pengguna/{id}/status",
            post(handlers::pengguna::toggle_status),
        )
        .route(
            "/pengguna/{id}/reset",
            post(handlers::pengguna::reset_password),
        )
        .route("/logout", post(handlers::pages::logout))
        .route("/profil", get(handlers::pages::profil_page))
        .route("/profil/ubah", post(handlers::pages::profil_submit))
        .route("/profil/2fa/mulai", post(handlers::tfa::profil_2fa_mulai))
        .route(
            "/profil/2fa/aktifkan",
            post(handlers::tfa::profil_2fa_aktifkan),
        )
        .route(
            "/profil/2fa/nonaktifkan",
            post(handlers::tfa::profil_2fa_nonaktifkan),
        )
        .route("/kelas-saya", get(handlers::wali_bk::kelas_saya))
        .route("/bk", get(handlers::wali_bk::bk_dashboard))
        .route(
            "/siswa/{id}/catatan-wali",
            post(handlers::wali_bk::add_catatan_wali),
        )
        .route(
            "/catatan-wali/{id}/hapus",
            post(handlers::wali_bk::delete_catatan_wali),
        )
        .route(
            "/siswa/{id}/catatan-bk",
            post(handlers::wali_bk::add_catatan_bk),
        )
        .route(
            "/catatan-bk/{id}/hapus",
            post(handlers::wali_bk::delete_catatan_bk),
        )
        .route("/persetujuan", get(handlers::persetujuan::list))
        .route(
            "/persetujuan/{id}/setujui",
            post(handlers::persetujuan::setujui),
        )
        .route(
            "/persetujuan/{id}/tolak",
            post(handlers::persetujuan::tolak),
        )
        .route(
            "/siswa/{id}/ajukan-buka-kunci",
            post(handlers::persetujuan::ajukan_buka_kunci),
        )
        .route("/tahun-ajaran-baru", get(handlers::persetujuan::kenaikan_page))
        .route(
            "/tahun-ajaran-baru/buat",
            post(handlers::persetujuan::kenaikan_create_ta),
        )
        .route(
            "/tahun-ajaran-baru/ajukan",
            post(handlers::persetujuan::kenaikan_ajukan),
        )
        .route(
            "/siswa/{id}/pindah-rombel",
            post(handlers::siswa::pindah_rombel),
        )
        .route("/import", get(handlers::import_data::page))
        .route(
            "/import/pratinjau",
            post(handlers::import_data::preview_upload),
        )
        .route(
            "/import/{id}/simpan",
            post(handlers::import_data::confirm_import),
        )
        .route(
            "/import/template.csv",
            get(handlers::import_data::template_csv),
        )
        .route("/export/siswa.csv", get(handlers::import_data::export_csv))
        .route(
            "/export/buku-induk-zip",
            get(handlers::import_data::export_zip),
        )
        .route("/notifikasi", get(handlers::notifikasi::page))
        .route(
            "/notifikasi/baca-semua",
            post(handlers::notifikasi::baca_semua),
        )
        .route(
            "/notifikasi/{id}/baca",
            post(handlers::notifikasi::baca),
        )
        .route("/backup", get(handlers::backup::page))
        .route("/backup/buat", post(handlers::backup::buat))
        .route("/backup/{nama}", get(handlers::backup::download))
        .route("/guru", get(handlers::guru::list).post(handlers::guru::create))
        .route("/guru/sk", get(handlers::guru::sk_page))
        .route("/guru/{id}", get(handlers::guru::detail))
        .route("/guru/{id}/penugasan", post(handlers::guru::add_penugasan))
        .route(
            "/penugasan/{id}/hapus",
            post(handlers::guru::delete_penugasan),
        )
        .route("/guru/{id}/peran", post(handlers::guru::add_peran))
        .route("/peran/{id}/hapus", post(handlers::guru::delete_peran))
        .route("/kurikulum", get(handlers::kurikulum::page))
        .route("/kurikulum/mapel", post(handlers::kurikulum::add_mapel))
        .route(
            "/kurikulum/mapel/{id}/hapus",
            post(handlers::kurikulum::delete_mapel),
        )
        .route("/jadwal", get(handlers::jadwal::page).post(handlers::jadwal::add))
        .route("/jadwal/{id}/hapus", post(handlers::jadwal::delete))
        .route(
            "/jadwal/{id}/pengganti",
            post(handlers::jadwal::add_pengganti),
        )
        .route("/absensi", get(handlers::absensi::harian_page))
        .route("/absensi/simpan", post(handlers::absensi::harian_save))
        .route("/mengajar", get(handlers::absensi::mengajar_page))
        .route(
            "/mengajar/{jadwal_id}",
            get(handlers::absensi::mengajar_detail),
        )
        .route(
            "/mengajar/{jadwal_id}/absensi",
            post(handlers::absensi::mengajar_save),
        )
        .route("/rapor", get(handlers::rapor::page))
        .route("/rapor/kunci", post(handlers::rapor::kunci))
        .route("/rapor/buka-kunci", post(handlers::rapor::buka_kunci))
        .route("/rapor/{id}", get(handlers::rapor::print_rapor))
        .route("/transkrip/{id}", get(handlers::rapor::transkrip))
        .route("/export/erapor.csv", get(handlers::rapor::export_erapor))
        .route("/siswa/{id}/nilai", post(handlers::rapor::add_nilai))
        .route("/nilai/{id}/ubah", post(handlers::rapor::update_nilai))
        .route("/nilai/{id}/hapus", post(handlers::rapor::delete_nilai))
        .route("/siswa/{id}/jurnal", post(handlers::siswa::add_jurnal))
        .route(
            "/jurnal/{id}/setujui",
            post(handlers::siswa::setujui_jurnal),
        )
        .route("/jurnal/{id}/hapus", post(handlers::siswa::delete_jurnal))
        .route(
            "/industri",
            get(handlers::industri::page).post(handlers::industri::add),
        )
        .route("/industri/{id}/status", post(handlers::industri::toggle))
        .route("/ppdb-admin", get(handlers::ppdb::admin_page))
        .route(
            "/ppdb-admin/gelombang",
            post(handlers::ppdb::create_gelombang),
        )
        .route(
            "/ppdb-admin/kuota",
            post(handlers::ppdb::create_kuota),
        )
        .route("/ppdb/{id}", get(handlers::ppdb::detail))
        .route(
            "/ppdb/berkas/{id}/file",
            get(handlers::ppdb::berkas_download),
        )
        .route("/ppdb/{id}/verifikasi", post(handlers::ppdb::verifikasi))
        .route("/ppdb/{id}/terima", post(handlers::ppdb::terima))
        .route("/ppdb/{id}/tolak", post(handlers::ppdb::tolak))
        .route(
            "/ppdb/{id}/daftar-ulang",
            post(handlers::ppdb::daftar_ulang),
        )
        .route("/keuangan", get(handlers::keuangan::dashboard))
        .route("/keuangan/jenis", get(handlers::keuangan::jenis_page))
        .route("/keuangan/jenis", post(handlers::keuangan::add_jenis))
        .route(
            "/keuangan/jenis/{id}/status",
            post(handlers::keuangan::toggle_jenis),
        )
        .route("/keuangan/tagihan", get(handlers::keuangan::tagihan_page))
        .route(
            "/keuangan/tagihan/baru",
            post(handlers::keuangan::tagihan_baru),
        )
        .route(
            "/keuangan/tagihan/massal",
            post(handlers::keuangan::tagihan_massal),
        )
        .route(
            "/keuangan/tagihan/{id}/bayar",
            post(handlers::keuangan::bayar_manual),
        )
        .route(
            "/keuangan/tagihan/{id}/bayar-gateway",
            post(handlers::keuangan::bayar_gateway),
        )
        .route(
            "/keuangan/pembayaran",
            get(handlers::keuangan::pembayaran_page),
        )
        .route(
            "/keuangan/pembayaran/{id}/verifikasi",
            post(handlers::keuangan::verifikasi),
        )
        .route(
            "/keuangan/pembayaran/{id}/tolak",
            post(handlers::keuangan::tolak_pembayaran),
        )
        .route(
            "/keuangan/pembayaran/{id}/kembali",
            post(handlers::keuangan::kembalikan),
        )
        .route(
            "/keuangan/kuitansi/{id}",
            get(handlers::keuangan::kuitansi),
        )
        .route("/export/keuangan.csv", get(handlers::keuangan::export_csv))
        .route("/portal-saya", get(handlers::portal::portal_saya))
        .route("/portal-saya/jurnal", post(handlers::portal::portal_jurnal))
        .route("/portal-saya/tracer", post(handlers::portal::portal_tracer))
        .route(
            "/portal-saya/lamar/{lowongan_id}",
            post(handlers::portal::portal_lamar),
        )
        .route("/orangtua-saya", get(handlers::portal::ortu_dashboard))
        .route(
            "/orangtua-saya/{siswa_id}",
            get(handlers::portal::ortu_detail),
        )
        .route("/industri-saya", get(handlers::portal::industri_portal))
        .route(
            "/industri-saya/nilai",
            post(handlers::portal::industri_nilai),
        )
        .route(
            "/pengguna/{id}/tambah-anak",
            post(handlers::pengguna::tambah_anak),
        )
        .route("/bkk", get(handlers::portal::bkk_page))
        .route("/bkk/lowongan", post(handlers::portal::bkk_add_lowongan))
        .route(
            "/bkk/lowongan/{id}/status",
            post(handlers::portal::bkk_toggle_lowongan),
        )
        .route("/tracer", get(handlers::portal::tracer_admin))
        .route(
            "/export/tracer.csv",
            get(handlers::portal::export_tracer),
        )
        .route(
            "/export/dapodik-gtk.csv",
            get(handlers::portal::export_dapodik_gtk),
        )
        .route(
            "/export/dapodik-rombel.csv",
            get(handlers::portal::export_dapodik_rombel),
        )
        .route("/export/pip.csv", get(handlers::portal::export_pip))
        .route("/audit", get(handlers::pages::audit_page))
        .route("/api/siswa", get(handlers::api::list_siswa))
        .route("/api/siswa/{id}", get(handlers::api::detail_siswa))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::auth_mw,
        ));

    let app = Router::new()
        .route(
            "/",
            get(|| async { axum::response::Redirect::to("/dashboard") }),
        )
        .route(
            "/login",
            get(handlers::pages::login_page).post(handlers::pages::login_submit),
        )
        .route("/healthz", get(handlers::pages::health))
        .route("/static/app.css", get(handlers::pages::css))
        .route("/static/icon.svg", get(handlers::pages::icon_svg))
        .route("/manifest.webmanifest", get(handlers::pages::manifest))
        .route("/sw.js", get(handlers::pages::service_worker))
        .route(
            "/login/2fa",
            get(handlers::tfa::login2fa_page).post(handlers::tfa::login2fa_submit),
        )
        .route("/ppdb", get(handlers::ppdb::publik))
        .route(
            "/ppdb/daftar",
            get(handlers::ppdb::daftar_page).post(handlers::ppdb::daftar_submit),
        )
        .route("/ppdb/cek", get(handlers::ppdb::cek_page))
        .route(
            "/webhook/pembayaran/{provider}",
            post(handlers::keuangan::webhook),
        )
        .merge(protected)
        .with_state(state);

    let addr = format!("{}:{}", host, port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!("[startup] Buku Induk SMK berjalan di http://{}", addr);
    eprintln!("[startup] Login TU awal: admin / admin123 (segera ganti password)");
    axum::serve(listener, app).await?;
    Ok(())
}
