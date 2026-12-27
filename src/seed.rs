use crate::auth::hash_password;
use crate::handlers::BindAll;
use crate::db::{col_i, new_id, now_str, Db};
use std::error::Error;

async fn exec(
    db: &Db,
    sql: &str,
    binds: Vec<crate::handlers::BV>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    sqlx::query(&db.q(sql))
        .with_args(&binds)
        .execute(&db.pool)
        .await?;
    Ok(())
}

async fn insert_user(
    db: &Db,
    sekolah_id: &str,
    nama: &str,
    username: &str,
    password: &str,
    role: &str,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let id = new_id();
    let hash = hash_password(password)?;
    exec(
        db,
        "INSERT INTO users (id, sekolah_id, nama, username, password_hash, role, aktif, rombel_id, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        vec![
            crate::handlers::BV::S(id.clone()),
            crate::handlers::BV::S(sekolah_id.to_string()),
            crate::handlers::BV::S(nama.to_string()),
            crate::handlers::BV::S(username.to_string()),
            crate::handlers::BV::S(hash),
            crate::handlers::BV::S(role.to_string()),
            crate::handlers::BV::I(1),
            crate::handlers::BV::O(None),
            crate::handlers::BV::S(now_str()),
        ],
    )
    .await?;
    Ok(id)
}

/// Seed awal bila database masih kosong: sekolah contoh, master data,
/// akun per peran, dan (kecuali SEED_DEMO=false) 3 siswa demo.
pub async fn seed_initial(db: &Db) -> Result<(), Box<dyn Error + Send + Sync>> {
    let rows = sqlx::query(&db.q("SELECT COUNT(*) AS c FROM sekolah"))
        .fetch_all(&db.pool)
        .await?;
    let count = rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    if count > 0 {
        return Ok(());
    }
    eprintln!("[seed] Database kosong - membuat data awal sekolah contoh...");

    let sekolah_id = new_id();
    exec(
        db,
        "INSERT INTO sekolah (id, nama, npsn, alamat, kepala_nama, kepala_nip, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7)",
        vec![
            crate::handlers::BV::S(sekolah_id.clone()),
            crate::handlers::BV::S("SMK Nusantara".to_string()),
            crate::handlers::BV::S("12345678".to_string()),
            crate::handlers::BV::S("Jl. Pendidikan No. 1".to_string()),
            crate::handlers::BV::S("Dr. Hj. Siti Aminah, M.Pd.".to_string()),
            crate::handlers::BV::S("19700101 199501 2 001".to_string()),
            crate::handlers::BV::S(now_str()),
        ],
    )
    .await?;

    let ta_lalu = new_id();
    let ta_aktif = new_id();
    let _ = sqlx::query(&db.q(
        "INSERT INTO tahun_ajaran (id, sekolah_id, nama, aktif, tanggal_mulai, tanggal_selesai) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(&ta_lalu)
    .bind(&sekolah_id)
    .bind("2024/2025")
    .bind(0)
    .bind("2024-07-15")
    .bind("2025-06-30")
    .execute(&db.pool)
    .await?;
    let _ = sqlx::query(&db.q(
        "INSERT INTO tahun_ajaran (id, sekolah_id, nama, aktif, tanggal_mulai, tanggal_selesai) VALUES ($1,$2,$3,$4,$5,$6)",
    ))
    .bind(&ta_aktif)
    .bind(&sekolah_id)
    .bind("2025/2026")
    .bind(1)
    .bind("2025-07-14")
    .bind("2026-06-30")
    .execute(&db.pool)
    .await?;

    let jurusan_defs: Vec<(&str, &str, &str)> = vec![
        ("PPLG", "Pengembangan Perangkat Lunak dan Gim", "Budi Santoso, S.Kom."),
        ("TJKT", "Teknik Jaringan Komputer dan Telekomunikasi", "Agus Wijaya, S.T."),
        ("DKV", "Desain Komunikasi Visual", "Rina Amelia, S.Sn."),
        ("AKL", "Akuntansi dan Keuangan Lembaga", "Dewi Lestari, S.E."),
        ("MPLB", "Manajemen Perkantoran dan Layanan Bisnis", "Fitri Rahmawati, S.Pd."),
        ("TOR", "Teknik Otomotif", "Joko Prasetyo, S.T."),
    ];
    let mut jurusan_ids: Vec<(String, String)> = Vec::new(); // (kode, id)
    for (kode, nama, kaprog) in &jurusan_defs {
        let id = new_id();
        let _ = sqlx::query(&db.q(
            "INSERT INTO jurusan (id, sekolah_id, kode, nama, kaprog_nama) VALUES ($1,$2,$3,$4,$5)",
        ))
        .bind(&id)
        .bind(&sekolah_id)
        .bind(kode)
        .bind(nama)
        .bind(kaprog)
        .execute(&db.pool)
        .await?;
        jurusan_ids.push((kode.to_string(), id));
    }
    let jur_of = |kode: &str| -> String {
        jurusan_ids
            .iter()
            .find(|(k, _)| k == kode)
            .map(|(_, id)| id.clone())
            .unwrap_or_default()
    };

    insert_user(db, &sekolah_id, "Admin Tata Usaha", "admin", "admin123", "tu").await?;
    insert_user(db, &sekolah_id, "Dr. Hj. Siti Aminah, M.Pd.", "kepsek", "kepsek123", "kepsek").await?;
    insert_user(db, &sekolah_id, "H. Muhammad Ridwan, S.Pd.", "wakasis", "wakasis123", "wakasis").await?;
    let wali_id = insert_user(db, &sekolah_id, "Sri Wahyuni, S.Pd.", "wali", "wali123", "wali_kelas").await?;
    insert_user(db, &sekolah_id, "Nur Hidayah, S.Psi.", "bk", "bk123", "guru_bk").await?;
    insert_user(db, &sekolah_id, "Operator Dapodik", "operator", "operator123", "operator").await?;

    // Rombel tahun aktif: (tingkat, kode jurusan, nama, wali_nama, wali_user_id, ruang)
    let rombel_defs: Vec<(i64, &str, &str, &str, Option<String>, &str)> = vec![
        (10, "PPLG", "X PPLG 1", "Sri Wahyuni, S.Pd.", Some(wali_id.clone()), "Lab RPL 1"),
        (10, "TJKT", "X TJKT 1", "Bambang Sutrisno, S.Kom.", None, "Lab TKJ 1"),
        (10, "DKV", "X DKV 1", "Rina Amelia, S.Sn.", None, "Studio DKV"),
        (11, "PPLG", "XI PPLG 1", "Sri Wahyuni, S.Pd.", None, "Lab RPL 1"),
        (12, "PPLG", "XII PPLG 1", "Sri Wahyuni, S.Pd.", None, "Lab RPL 2"),
    ];
    let mut rombel_ids: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (tingkat, kode, nama, wali_nama, wali_user, ruang) in &rombel_defs {
        let id = new_id();
        let _ = sqlx::query(&db.q(
            "INSERT INTO rombel (id, sekolah_id, tahun_ajaran_id, jurusan_id, nama, tingkat, wali_nama, wali_user_id, ruang) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        ))
        .bind(&id)
        .bind(&sekolah_id)
        .bind(&ta_aktif)
        .bind(jur_of(kode))
        .bind(nama)
        .bind(*tingkat)
        .bind(wali_nama)
        .bind(wali_user)
        .bind(ruang)
        .execute(&db.pool)
        .await?;
        rombel_ids.insert(nama.to_string(), id);
    }
    let _ = sqlx::query(&db.q("UPDATE users SET rombel_id = $1 WHERE id = $2"))
        .bind(rombel_ids.get("X PPLG 1").cloned().unwrap_or_default())
        .bind(&wali_id)
        .execute(&db.pool)
        .await?;

    let seed_demo = std::env::var("SEED_DEMO").map(|v| v != "false" && v != "0").unwrap_or(true);
    if seed_demo {
        seed_demo_siswa(db, &sekolah_id, &ta_aktif, &jur_of, &rombel_ids).await?;
        eprintln!("[seed] 3 siswa demo dibuat. Set SEED_DEMO=false untuk instalasi produksi yang bersih.");
        // Akun portal demo Fase 5: siswa (Andi), orang tua (Andi), industri (PT Digital Nusantara).
        let arows = sqlx::query(&db.q(
            "SELECT id FROM siswa WHERE nomor_induk = '2023/PPLG/001' LIMIT 1",
        ))
        .fetch_all(&db.pool)
        .await?;
        if let Some(ar) = arows.into_iter().next() {
            let andi_id = crate::db::col_s(&ar, "id");
            if let Ok(uid) = insert_user(db, &sekolah_id, "Andi Pratama (demo)", "siswa1", "siswa123", "siswa").await {
                let _ = sqlx::query(&db.q("UPDATE users SET siswa_id = $1 WHERE id = $2"))
                    .bind(&andi_id)
                    .bind(&uid)
                    .execute(&db.pool)
                    .await;
            }
            if let Ok(uid) = insert_user(db, &sekolah_id, "Orang Tua Andi (demo)", "ortu1", "ortu123", "orang_tua").await {
                let _ = sqlx::query(&db.q("UPDATE users SET siswa_id = $1, email = $2 WHERE id = $3"))
                    .bind(&andi_id)
                    .bind("ortu.contoh@sekolah.local")
                    .bind(&uid)
                    .execute(&db.pool)
                    .await;
            }
        }
        if let Ok(iuid) = insert_user(db, &sekolah_id, "HRD PT Digital Nusantara (demo)", "industri1", "industri123", "industri").await {
            let iid = new_id();
            let _ = sqlx::query(&db.q(
                "INSERT INTO industri_pkl (id, sekolah_id, user_id, nama, alamat, kontak, penanggung_jawab, mou_nomor, mou_mulai, mou_selesai, aktif, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
            ))
            .bind(&iid)
            .bind(&sekolah_id)
            .bind(&iuid)
            .bind("PT Digital Nusantara (demo)")
            .bind("Kawasan Industri Nusantara")
            .bind("hrd@digitalnusantara.contoh")
            .bind("HRD")
            .bind("MoU-DEMO-001")
            .bind("2025-01-01")
            .bind("2027-12-31")
            .bind(1)
            .bind(now_str())
            .execute(&db.pool)
            .await;
            let _ = sqlx::query(&db.q(
                "UPDATE pkl SET industri_id = $1 WHERE industri LIKE 'PT Digital Nusantara%'",
            ))
            .bind(&iid)
            .execute(&db.pool)
            .await;
        }
        eprintln!("[seed] Akun portal demo Fase 5: siswa1/siswa123, ortu1/ortu123, industri1/industri123");
    }
    eprintln!("[seed] Selesai. Akun awal: admin/admin123, kepsek/kepsek123, wakasis/wakasis123, wali/wali123, bk/bk123, operator/operator123");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn seed_demo_siswa(
    db: &Db,
    sekolah_id: &str,
    ta_aktif: &str,
    jur_of: &dyn Fn(&str) -> String,
    rombel_ids: &std::collections::HashMap<String, String>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    use crate::handlers::BV;
    struct DemoSiswa {
        nomor_induk: &'static str,
        nisn: &'static str,
        nama: &'static str,
        rombel: &'static str,
        kode: &'static str,
        tingkat: i64,
        tahun_masuk: i64,
        tanggal_masuk: &'static str,
        status_awal: &'static str,
        asal_sekolah: &'static str,
    }
    let demos = vec![
        DemoSiswa {
            nomor_induk: "2023/PPLG/001",
            nisn: "0012345678",
            nama: "Andi Pratama",
            rombel: "XII PPLG 1",
            kode: "PPLG",
            tingkat: 12,
            tahun_masuk: 2023,
            tanggal_masuk: "2023-07-17",
            status_awal: "Baru",
            asal_sekolah: "SMP Negeri 1 Nusantara",
        },
        DemoSiswa {
            nomor_induk: "2025/TJKT/001",
            nisn: "0056789012",
            nama: "Bunga Citra Lestari",
            rombel: "X TJKT 1",
            kode: "TJKT",
            tingkat: 10,
            tahun_masuk: 2025,
            tanggal_masuk: "2025-07-14",
            status_awal: "Baru",
            asal_sekolah: "MTs Al-Hikmah",
        },
        DemoSiswa {
            nomor_induk: "2024/DKV/007",
            nisn: "0098765432",
            nama: "Rizky Ramadhan",
            rombel: "X DKV 1",
            kode: "DKV",
            tingkat: 10,
            tahun_masuk: 2024,
            tanggal_masuk: "2025-01-06",
            status_awal: "Pindahan",
            asal_sekolah: "SMP Swasta Cendekia",
        },
    ];
    for d in &demos {
        let sid = new_id();
        let rid = rombel_ids.get(d.rombel).cloned().unwrap_or_default();
        exec(
            db,
            "INSERT INTO siswa (id, sekolah_id, nomor_induk, nis, nisn, nama, tempat_lahir, tanggal_lahir, jenis_kelamin, agama, alamat, telepon, email, gol_darah, tinggi_badan, berat_badan, keterangan_kesehatan, bahasa_rumah, anak_ke, jumlah_saudara, status_awal, tanggal_masuk, tahun_masuk, asal_sekolah, rombel_id, jurusan_id, tingkat, status, created_at, updated_at) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29,$30)",
            vec![
                BV::S(sid.clone()),
                BV::S(sekolah_id.to_string()),
                BV::S(d.nomor_induk.to_string()),
                BV::O(Some("1001".to_string())),
                BV::O(Some(d.nisn.to_string())),
                BV::S(d.nama.to_string()),
                BV::S("Nusantara".to_string()),
                BV::S("2010-05-17".to_string()),
                BV::S(if d.nama.starts_with("Bunga") { "P" } else { "L" }.to_string()),
                BV::S("Islam".to_string()),
                BV::S("Jl. Merdeka No. 10".to_string()),
                BV::S("081200000000".to_string()),
                BV::O(None),
                BV::S("O".to_string()),
                BV::N(Some(165)),
                BV::N(Some(55)),
                BV::O(None),
                BV::S("Bahasa Indonesia".to_string()),
                BV::N(Some(1)),
                BV::N(Some(2)),
                BV::S(d.status_awal.to_string()),
                BV::S(d.tanggal_masuk.to_string()),
                BV::I(d.tahun_masuk),
                BV::S(d.asal_sekolah.to_string()),
                BV::O(Some(rid.clone())),
                BV::O(Some(jur_of(d.kode))),
                BV::I(d.tingkat),
                BV::S("Aktif".to_string()),
                BV::S(now_str()),
                BV::S(now_str()),
            ],
        )
        .await?;
        for hubungan in ["Ayah", "Ibu"] {
            exec(
                db,
                "INSERT INTO orang_tua (id, siswa_id, hubungan, nama, nik, pendidikan, pekerjaan, penghasilan, agama, alamat, telepon, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
                vec![
                    BV::S(new_id()),
                    BV::S(sid.clone()),
                    BV::S(hubungan.to_string()),
                    BV::S(format!("{} {} (demo)", hubungan, d.nama.rsplit(' ').next().unwrap_or(""))),
                    BV::O(Some("3201010101800001".to_string())),
                    BV::S("SMA/SMK".to_string()),
                    BV::S("Wiraswasta".to_string()),
                    BV::S("Rp1.500.000 - Rp3.000.000".to_string()),
                    BV::S("Islam".to_string()),
                    BV::S("Jl. Merdeka No. 10".to_string()),
                    BV::S("081300000000".to_string()),
                    BV::O(None),
                ],
            )
            .await?;
        }
        exec(
            db,
            "INSERT INTO pendidikan_sebelumnya (id, siswa_id, jenjang, nama_sekolah, alamat, tahun_lulus, nomor_ijazah) VALUES ($1,$2,$3,$4,$5,$6,$7)",
            vec![
                BV::S(new_id()),
                BV::S(sid.clone()),
                BV::S("SMP/MTs".to_string()),
                BV::S(d.asal_sekolah.to_string()),
                BV::O(None),
                BV::N(Some(d.tahun_masuk)),
                BV::O(Some("SKL-2025-001".to_string())),
            ],
        )
        .await?;
        exec(
            db,
            "INSERT INTO siswa_kelas_history (id, siswa_id, sekolah_id, tahun_ajaran_id, rombel_id, jurusan_id, tingkat, wali_nama, status, catatan, berlaku_dari, berlaku_sampai, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
            vec![
                BV::S(new_id()),
                BV::S(sid.clone()),
                BV::S(sekolah_id.to_string()),
                BV::S(ta_aktif.to_string()),
                BV::O(Some(rid.clone())),
                BV::O(Some(jur_of(d.kode))),
                BV::I(d.tingkat),
                BV::S("Sri Wahyuni, S.Pd.".to_string()),
                BV::S("Aktif".to_string()),
                BV::S("Penempatan awal (data demo)".to_string()),
                BV::S(d.tanggal_masuk.to_string()),
                BV::O(None),
                BV::S(now_str()),
            ],
        )
        .await?;
        if d.tingkat == 12 {
            exec(
                db,
                "INSERT INTO prestasi (id, siswa_id, tanggal, nama, tingkat, penyelenggara, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7)",
                vec![
                    BV::S(new_id()),
                    BV::S(sid.clone()),
                    BV::S("2025-02-10".to_string()),
                    BV::S("Juara 1 Lomba Kompetensi Siswa (LKS) - Web Design".to_string()),
                    BV::S("Kabupaten".to_string()),
                    BV::S("Dinas Pendidikan".to_string()),
                    BV::O(None),
                ],
            )
            .await?;
            exec(
                db,
                "INSERT INTO pkl (id, siswa_id, industri, alamat_industri, pembimbing_industri, guru_pembimbing, mulai, selesai, nilai, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
                vec![
                    BV::S(new_id()),
                    BV::S(sid.clone()),
                    BV::S("PT Digital Nusantara (demo)".to_string()),
                    BV::O(None),
                    BV::S("Tim HRD".to_string()),
                    BV::S("Sri Wahyuni, S.Pd.".to_string()),
                    BV::S("2025-07-01".to_string()),
                    BV::S("2025-09-30".to_string()),
                    BV::S("Sangat Baik".to_string()),
                    BV::O(None),
                ],
            )
            .await?;
            exec(
                db,
                "INSERT INTO ukk (id, siswa_id, skema, lsp, tanggal, hasil, nomor_sertifikat, nilai) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
                vec![
                    BV::S(new_id()),
                    BV::S(sid.clone()),
                    BV::S("Junior Web Developer (demo)".to_string()),
                    BV::S("LSP Informatika".to_string()),
                    BV::S("2025-11-20".to_string()),
                    BV::S("Kompeten".to_string()),
                    BV::S("SERT-2025-001".to_string()),
                    BV::O(None),
                ],
            )
            .await?;
        }
        if d.status_awal == "Pindahan" {
            exec(
                db,
                "INSERT INTO mutasi (id, siswa_id, jenis, tanggal, sekolah_lawan, alasan, nomor_surat, keterangan) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
                vec![
                    BV::S(new_id()),
                    BV::S(sid.clone()),
                    BV::S("Masuk".to_string()),
                    BV::S(d.tanggal_masuk.to_string()),
                    BV::S(d.asal_sekolah.to_string()),
                    BV::S("Mengikuti orang tua pindah tugas (demo)".to_string()),
                    BV::O(None),
                    BV::O(None),
                ],
            )
            .await?;
        }
    }
    Ok(())
}

/// Isi mata pelajaran bawaan bila tabel mapel masih kosong (idempoten).
pub async fn ensure_fase3_reference(db: &Db) -> Result<(), Box<dyn Error + Send + Sync>> {
    let srows = sqlx::query(&db.q("SELECT id FROM sekolah ORDER BY created_at LIMIT 1"))
        .fetch_all(&db.pool)
        .await?;
    let sekolah_id = match srows.into_iter().next() {
        Some(r) => crate::db::col_s(&r, "id"),
        None => return Ok(()),
    };
    if sekolah_id.is_empty() {
        return Ok(());
    }
    let crows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM mapel WHERE sekolah_id = $1",
    ))
    .bind(&sekolah_id)
    .fetch_all(&db.pool)
    .await?;
    let count = crows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    if count > 0 {
        return Ok(());
    }
    // Peta kode jurusan -> id
    let jrows = sqlx::query(&db.q(
        "SELECT id, kode FROM jurusan WHERE sekolah_id = $1",
    ))
    .bind(&sekolah_id)
    .fetch_all(&db.pool)
    .await?;
    let mut jur_id: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for r in &jrows {
        jur_id.insert(
            crate::db::col_s(r, "kode").to_uppercase(),
            crate::db::col_s(r, "id"),
        );
    }
    // (kode, nama, kelompok, kode_jurusan_opsional)
    let defs: Vec<(&str, &str, &str, Option<&str>)> = vec![
        ("AGAMA", "Pendidikan Agama dan Budi Pekerti", "A", None),
        ("PPKN", "Pendidikan Pancasila", "A", None),
        ("BINDO", "Bahasa Indonesia", "A", None),
        ("MAT", "Matematika", "A", None),
        ("BING", "Bahasa Inggris", "A", None),
        ("SEJ", "Sejarah Indonesia", "A", None),
        ("PJOK", "Pendidikan Jasmani Olahraga dan Kesehatan", "B", None),
        ("INF", "Informatika", "B", None),
        ("P5", "Projek Penguatan Profil Pelajar Pancasila", "Projek", None),
        ("WEB", "Pemrograman Web", "C", Some("PPLG")),
        ("BASIS", "Basis Data", "C", Some("PPLG")),
        ("PBO", "Pemrograman Berorientasi Objek", "C", Some("PPLG")),
        ("PL", "Proyek Perangkat Lunak", "C", Some("PPLG")),
        ("JARKOM", "Dasar Jaringan Komputer", "C", Some("TJKT")),
        ("SRV", "Administrasi Server", "C", Some("TJKT")),
        ("TELKOM", "Teknik Telekomunikasi", "C", Some("TJKT")),
        ("DASNIT", "Dasar Desain Visual", "C", Some("DKV")),
        ("ILUS", "Ilustrasi", "C", Some("DKV")),
        ("TIPO", "Tipografi", "C", Some("DKV")),
        ("DASAK", "Dasar Akuntansi", "C", Some("AKL")),
        ("PAK", "Praktikum Akuntansi Perusahaan Jasa", "C", Some("AKL")),
        ("ARSIP", "Kearsipan Digital", "C", Some("MPLB")),
        ("LAYAN", "Layanan Perkantoran", "C", Some("MPLB")),
        ("TDO", "Teknik Dasar Otomotif", "C", Some("TOR")),
        ("PKR", "Perawatan Kendaraan Ringan", "C", Some("TOR")),
    ];
    for (kode, nama, kelompok, jk) in &defs {
        let jid: Option<String> = jk.and_then(|k| jur_id.get(k)).cloned();
        let _ = sqlx::query(&db.q(
            "INSERT INTO mapel (id, sekolah_id, kode, nama, kelompok, kurikulum, fase, jurusan_id, tingkat) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        ))
        .bind(new_id())
        .bind(&sekolah_id)
        .bind(kode)
        .bind(nama)
        .bind(kelompok)
        .bind("Merdeka")
        .bind("E/F")
        .bind(jid)
        .bind(Option::<i64>::None)
        .execute(&db.pool)
        .await;
    }
    eprintln!("[seed] Mata pelajaran bawaan Fase 3 dibuat ({} mapel).", defs.len());
    Ok(())
}

/// Isi jenis tagihan bawaan bila tabel masih kosong (idempoten).
pub async fn ensure_fase4_reference(db: &Db) -> Result<(), Box<dyn Error + Send + Sync>> {
    let srows = sqlx::query(&db.q("SELECT id FROM sekolah ORDER BY created_at LIMIT 1"))
        .fetch_all(&db.pool)
        .await?;
    let sekolah_id = match srows.into_iter().next() {
        Some(r) => crate::db::col_s(&r, "id"),
        None => return Ok(()),
    };
    if sekolah_id.is_empty() {
        return Ok(());
    }
    let crows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM jenis_tagihan WHERE sekolah_id = $1",
    ))
    .bind(&sekolah_id)
    .fetch_all(&db.pool)
    .await?;
    let count = crows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0);
    if count > 0 {
        return Ok(());
    }
    let defs: Vec<(&str, &str, i64, &str, &str)> = vec![
        ("SPP", "SPP Bulanan", 150000, "Bulanan", "berkala"),
        ("DU", "Daftar Ulang", 500000, "Sekali", "daftar_ulang"),
        ("PPDBFEE", "Biaya Pendaftaran PPDB", 50000, "Sekali", "pendaftaran"),
    ];
    for (kode, nama, nominal, freq, konteks) in &defs {
        let _ = sqlx::query(&db.q(
            "INSERT INTO jenis_tagihan (id, sekolah_id, kode, nama, nominal, frekuensi, konteks, tahun_ajaran_id, aktif, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        ))
        .bind(new_id())
        .bind(&sekolah_id)
        .bind(kode)
        .bind(nama)
        .bind(nominal)
        .bind(freq)
        .bind(konteks)
        .bind(Option::<String>::None)
        .bind(1)
        .bind(now_str())
        .execute(&db.pool)
        .await;
    }
    eprintln!("[seed] Jenis tagihan bawaan Fase 4 dibuat ({} jenis).", defs.len());
    Ok(())
}
