use super::{
    err_response, flash_of, format_rupiah, html_response, load_sekolah, non_empty, parse_opt_i64,
    redirect_to, BindAll, BV,
};
use crate::auth::AuthUser;
use crate::db::{audit, col_i, new_id, now_str};
use crate::models::{JenisTagihan, Pembayaran, Tagihan, PEMBAYARAN_SELECT, TAGIHAN_SELECT};
use crate::views::{
    shell_for, JenisView, KeuanganDashboardTemplate, KeuanganJenisTemplate,
    KeuanganPembayaranTemplate, KeuanganTagihanTemplate, KuitansiTemplate, Opt, PembayaranView,
    StatItem, TagihanView,
};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Arc;

type HmacSha256 = Hmac<Sha256>;

fn forbidden() -> Response {
    err_response(StatusCode::FORBIDDEN, "Anda tidak memiliki izin untuk aksi ini.")
}

fn is_bendahara(user: &AuthUser) -> bool {
    user.role == "bendahara"
}

fn can_manage(user: &AuthUser) -> bool {
    user.is_tu() || is_bendahara(user)
}

fn can_view(user: &AuthUser) -> bool {
    user.is_tu() || is_bendahara(user) || user.is_kepsek()
}

pub fn tagihan_status_class(status: &str) -> &'static str {
    match status {
        "Lunas" => "badge-green",
        "Sebagian" => "badge-amber",
        _ => "badge-gray",
    }
}

pub fn pembayaran_status_class(status: &str) -> &'static str {
    match status {
        "Terverifikasi" => "badge-green",
        "Menunggu Verifikasi" => "badge-amber",
        "Dikembalikan" => "badge-gray",
        _ => "badge-gray",
    }
}

pub fn tagihan_view(t: &Tagihan) -> TagihanView {
    TagihanView {
        id: t.id.clone(),
        siswa_id: t.siswa_id.clone(),
        siswa_nama: t.siswa_nama.clone(),
        nomor_induk: t.nomor_induk.clone(),
        pendaftar_nama: t.pendaftar_nama.clone(),
        jenis_nama: t.jenis_nama.clone(),
        periode: t.periode.clone(),
        nominal_label: format_rupiah(t.nominal),
        dibayar_label: format_rupiah(t.dibayar),
        sisa_label: format_rupiah((t.nominal - t.dibayar).max(0)),
        status: t.status.clone(),
        status_class: tagihan_status_class(&t.status).to_string(),
        jatuh_tempo: t.jatuh_tempo.clone(),
    }
}

fn can_verify(user: &AuthUser, p: &Pembayaran) -> bool {
    (is_bendahara(user) || user.is_kepsek() || user.is_tu())
        && p.status == "Menunggu Verifikasi"
        && p.dicatat_oleh_user != user.user_id
}

pub fn pembayaran_view(p: &Pembayaran, user: &AuthUser) -> PembayaranView {
    PembayaranView {
        id: p.id.clone(),
        tagihan_id: p.tagihan_id.clone(),
        siswa_nama: p.siswa_nama.clone(),
        jenis_nama: p.jenis_nama.clone(),
        jumlah_label: format_rupiah(p.jumlah),
        metode: p.metode.clone(),
        kanal: p.kanal.clone(),
        gateway_ref: p.gateway_ref.clone(),
        bukti_nomor: p.bukti_nomor.clone(),
        dibayar_oleh: p.dibayar_oleh.clone(),
        status: p.status.clone(),
        status_class: pembayaran_status_class(&p.status).to_string(),
        nomor_kuitansi: p.nomor_kuitansi.clone(),
        dicatat_oleh_nama: p.dicatat_oleh_nama.clone(),
        created_at: p.created_at.clone(),
        can_verify: can_verify(user, p),
        can_refund: user.is_kepsek() && p.status == "Terverifikasi",
    }
}

pub async fn recompute_tagihan(db: &crate::db::Db, tagihan_id: &str) {
    let rows = sqlx::query(&db.q(
        "SELECT nominal FROM tagihan WHERE id = $1",
    ))
    .bind(tagihan_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    let nominal = rows.into_iter().next().map(|r| col_i(&r, "nominal")).unwrap_or(0);
    let rows = sqlx::query(&db.q(
        "SELECT COALESCE(SUM(jumlah),0) AS s FROM pembayaran WHERE tagihan_id = $1 AND status = 'Terverifikasi'",
    ))
    .bind(tagihan_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    let dibayar = rows.into_iter().next().map(|r| col_i(&r, "s")).unwrap_or(0);
    let status = if nominal > 0 && dibayar >= nominal {
        "Lunas"
    } else if dibayar > 0 {
        "Sebagian"
    } else {
        "Belum Lunas"
    };
    let _ = sqlx::query(&db.q("UPDATE tagihan SET status = $1 WHERE id = $2"))
        .bind(status)
        .bind(tagihan_id)
        .execute(&db.pool)
        .await;
}

async fn next_kuitansi(db: &crate::db::Db, sekolah_id: &str) -> String {
    let rows = sqlx::query(&db.q(
        "SELECT COUNT(*) AS c FROM pembayaran WHERE sekolah_id = $1 AND status = 'Terverifikasi' AND nomor_kuitansi IS NOT NULL",
    ))
    .bind(sekolah_id)
    .fetch_all(&db.pool)
    .await
    .unwrap_or_default();
    let n = rows.into_iter().next().map(|r| col_i(&r, "c")).unwrap_or(0) + 1;
    format!("KW-{}-{:05}", crate::db::today_str().replace('-', ""), n)
}

fn parse_rupiah(s: &str) -> Option<i64> {
    let cleaned: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if cleaned.is_empty() {
        None
    } else {
        cleaned.parse::<i64>().ok()
    }
}

// ---------- Dashboard ----------

pub async fn dashboard(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let sekolah = user.sekolah_id.clone();
    let binds: Vec<BV> = vec![BV::S(sekolah.clone())];
    let sql = format!(
        "{} WHERE t.sekolah_id = $1 ORDER BY t.created_at DESC LIMIT 5000",
        TAGIHAN_SELECT
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let all: Vec<Tagihan> = rows.iter().map(Tagihan::from_row).collect();
    let total_tagihan = all.len() as i64;
    let belum_lunas = all.iter().filter(|t| t.status != "Lunas").count() as i64;
    let tunggakan: i64 = all
        .iter()
        .map(|t| (t.nominal - t.dibayar).max(0))
        .sum();

    let month_start = format!("{}-01", &crate::db::today_str()[..7]);
    let mrows = sqlx::query(&st.db.q(
        "SELECT COALESCE(SUM(jumlah),0) AS s FROM pembayaran WHERE sekolah_id = $1 AND status = 'Terverifikasi' AND created_at >= $2",
    ))
    .bind(&sekolah)
    .bind(&month_start)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let diterima = mrows.into_iter().next().map(|r| col_i(&r, "s")).unwrap_or(0);

    let wrows = sqlx::query(&st.db.q(&format!(
        "{} WHERE p.sekolah_id = $1 AND p.status = 'Menunggu Verifikasi' ORDER BY p.created_at DESC LIMIT 50",
        PEMBAYARAN_SELECT
    )))
    .bind(&sekolah)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let menunggu: Vec<PembayaranView> = wrows
        .iter()
        .map(|r| pembayaran_view(&Pembayaran::from_row(r), &user))
        .collect();

    let jrows = sqlx::query(&st.db.q(
        "SELECT jt.nama AS label, COUNT(*) AS c, COALESCE(SUM(p.jumlah),0) AS s \
         FROM pembayaran p JOIN tagihan t ON t.id = p.tagihan_id \
         LEFT JOIN jenis_tagihan jt ON jt.id = t.jenis_tagihan_id \
         WHERE p.sekolah_id = $1 AND p.status = 'Terverifikasi' \
         GROUP BY jt.nama ORDER BY s DESC",
    ))
    .bind(&sekolah)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let per_jenis: Vec<StatItem> = jrows
        .iter()
        .map(|r| StatItem {
            label: format!(
                "{} — {}",
                crate::db::col_s(r, "label"),
                format_rupiah(col_i(r, "s"))
            ),
            jumlah: col_i(r, "c"),
            persen: 0,
        })
        .collect();

    html_response(KeuanganDashboardTemplate {
        shell: shell_for(&st.db, &user, "Keuangan Sekolah", flash_of(&params)).await,
        total_tagihan,
        belum_lunas,
        tunggakan_label: format_rupiah(tunggakan),
        diterima_bulan_label: format_rupiah(diterima),
        menunggu,
        per_jenis,
    })
}

// ---------- Jenis tagihan ----------

pub async fn jenis_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM jenis_tagihan WHERE sekolah_id = $1 ORDER BY konteks, nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<JenisView> = rows
        .iter()
        .map(|r| {
            let j = JenisTagihan::from_row(r);
            JenisView {
                id: j.id.clone(),
                kode: j.kode.clone(),
                nama: j.nama.clone(),
                nominal_label: format_rupiah(j.nominal),
                frekuensi: j.frekuensi.clone(),
                konteks: j.konteks.clone(),
                aktif_label: if j.aktif { "Aktif" } else { "Tidak Aktif" }.to_string(),
            }
        })
        .collect();
    html_response(KeuanganJenisTemplate {
        shell: shell_for(&st.db, &user, "Jenis Tagihan", flash_of(&params)).await,
        rows: items,
        ta_options: crate::handlers::guru::ta_options(&st, &user.sekolah_id).await,
        can_manage: can_manage(&user),
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JenisForm {
    pub kode: String,
    pub nama: String,
    pub nominal: String,
    pub frekuensi: String,
    pub konteks: String,
    pub tahun_ajaran_id: String,
}

pub async fn add_jenis(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<JenisForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let nominal = parse_rupiah(&f.nominal).unwrap_or(0);
    if f.nama.trim().is_empty() || nominal <= 0 {
        return redirect_to("/keuangan/jenis?msg=Nama+dan+nominal+(>0)+wajib+diisi");
    }
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO jenis_tagihan (id, sekolah_id, kode, nama, nominal, frekuensi, konteks, tahun_ajaran_id, aktif, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(non_empty(&f.kode).map(|k| k.to_uppercase()))
    .bind(f.nama.trim())
    .bind(nominal)
    .bind(non_empty(&f.frekuensi).unwrap_or_else(|| "Sekali".to_string()))
    .bind(non_empty(&f.konteks).unwrap_or_else(|| "berkala".to_string()))
    .bind(non_empty(&f.tahun_ajaran_id))
    .bind(1)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_jenis_tagihan", "jenis_tagihan", &id, f.nama.trim()).await;
    redirect_to("/keuangan/jenis?msg=Jenis+tagihan+ditambahkan")
}

pub async fn toggle_jenis(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(
        "SELECT aktif FROM jenis_tagihan WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let cur = rows.into_iter().next().map(|r| col_i(&r, "aktif")).unwrap_or(1);
    let _ = sqlx::query(&st.db.q(
        "UPDATE jenis_tagihan SET aktif = $1 WHERE id = $2 AND sekolah_id = $3",
    ))
    .bind(if cur != 0 { 0 } else { 1 })
    .bind(&id)
    .bind(&user.sekolah_id)
    .execute(&st.db.pool)
    .await;
    redirect_to("/keuangan/jenis?msg=Status+jenis+tagihan+diperbarui")
}

// ---------- Tagihan ----------

pub async fn tagihan_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let q = params.get("q").cloned().unwrap_or_default();
    let f_status = params.get("status").cloned().unwrap_or_default();
    let mut binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone())];
    let mut conds: Vec<String> = vec!["t.sekolah_id = $1".to_string()];
    if !q.trim().is_empty() {
        let like = format!("%{}%", q.trim().to_lowercase());
        binds.push(BV::S(like.clone()));
        conds.push(format!("LOWER(s.nama) LIKE ${}", binds.len()));
        binds.push(BV::S(like));
        conds.push(format!("LOWER(pp.nama) LIKE ${}", binds.len()));
        // Gabungkan dua kondisi pencarian dengan OR melalui kurung:
        let n = conds.len();
        let c2 = conds.remove(n - 1);
        let c1 = conds.remove(n - 2);
        conds.push(format!("({} OR {})", c1, c2));
    }
    if !f_status.is_empty() {
        binds.push(BV::S(f_status.clone()));
        conds.push(format!("t.status = ${}", binds.len()));
    }
    let sql = format!(
        "{} WHERE {} ORDER BY t.created_at DESC LIMIT 200",
        TAGIHAN_SELECT,
        conds.join(" AND ")
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let items: Vec<TagihanView> = rows.iter().map(|r| tagihan_view(&Tagihan::from_row(r))).collect();

    let srows = sqlx::query(&st.db.q(
        "SELECT id, nama, nomor_induk FROM siswa WHERE sekolah_id = $1 ORDER BY nama LIMIT 1000",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let siswa_options: Vec<Opt> = srows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} ({})",
                crate::db::col_s(r, "nama"),
                crate::db::col_s(r, "nomor_induk")
            ),
        })
        .collect();
    let jrows = sqlx::query(&st.db.q(
        "SELECT * FROM jenis_tagihan WHERE sekolah_id = $1 AND aktif = 1 ORDER BY nama",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jenis_options: Vec<Opt> = jrows
        .iter()
        .map(|r| {
            let j = JenisTagihan::from_row(r);
            Opt {
                id: j.id.clone(),
                label: format!("{} — {}", j.nama, format_rupiah(j.nominal)),
            }
        })
        .collect();
    let jurows = sqlx::query(&st.db.q(
        "SELECT * FROM jurusan WHERE sekolah_id = $1 ORDER BY kode",
    ))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let jurusan_options: Vec<Opt> = jurows
        .iter()
        .map(|r| Opt {
            id: crate::db::col_s(r, "id"),
            label: format!(
                "{} - {}",
                crate::db::col_s(r, "kode"),
                crate::db::col_s(r, "nama")
            ),
        })
        .collect();

    html_response(KeuanganTagihanTemplate {
        shell: shell_for(&st.db, &user, "Kelola Tagihan", flash_of(&params)).await,
        rows: items,
        siswa_options,
        jenis_options,
        jurusan_options,
        can_manage: can_manage(&user),
        f_status,
        q,
    })
}

async fn jenis_by_id(st: &AppState, sekolah_id: &str, id: &str) -> Option<JenisTagihan> {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM jenis_tagihan WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(id)
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| JenisTagihan::from_row(&r))
}

async fn insert_tagihan(
    st: &AppState,
    user: &AuthUser,
    siswa_id: Option<String>,
    pendaftar_id: Option<String>,
    jenis: &JenisTagihan,
    ta_id: Option<String>,
    periode: &str,
    jatuh_tempo: Option<String>,
    terbit: &str,
) -> String {
    let id = new_id();
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO tagihan (id, sekolah_id, siswa_id, pendaftar_id, jenis_tagihan_id, tahun_ajaran_id, periode, nominal, terbit_dari, status, jatuh_tempo, created_by, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .bind(siswa_id)
    .bind(pendaftar_id)
    .bind(&jenis.id)
    .bind(ta_id)
    .bind(periode)
    .bind(jenis.nominal)
    .bind(terbit)
    .bind("Belum Lunas")
    .bind(jatuh_tempo)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    id
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TagihanBaruForm {
    pub siswa_id: String,
    pub jenis_tagihan_id: String,
    pub periode: String,
    pub jatuh_tempo: String,
}

pub async fn tagihan_baru(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<TagihanBaruForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let jenis = match jenis_by_id(&st, &user.sekolah_id, f.jenis_tagihan_id.trim()).await {
        Some(j) => j,
        None => return redirect_to("/keuangan/tagihan?msg=Jenis+tagihan+tidak+ditemukan"),
    };
    if f.siswa_id.trim().is_empty() {
        return redirect_to("/keuangan/tagihan?msg=Pilih+siswa+terlebih+dahulu");
    }
    let (ta_id, _) = ta_aktif_pub(&st, &user).await;
    insert_tagihan(
        &st,
        &user,
        Some(f.siswa_id.trim().to_string()),
        None,
        &jenis,
        ta_id,
        f.periode.trim(),
        non_empty(&f.jatuh_tempo),
        "manual",
    )
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tambah_tagihan", "tagihan", "", &jenis.nama).await;
    redirect_to("/keuangan/tagihan?msg=Tagihan+ditambahkan")
}

async fn ta_aktif_pub(st: &AppState, user: &AuthUser) -> (Option<String>, String) {
    match super::ta_aktif(&st.db, &user.sekolah_id).await {
        Some((id, nama)) => (Some(id), nama),
        None => (None, String::new()),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MassalForm {
    pub jenis_tagihan_id: String,
    pub periode: String,
    pub jatuh_tempo: String,
    pub jurusan_id: String,
    pub tingkat: String,
}

pub async fn tagihan_massal(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Form(f): Form<MassalForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let jenis = match jenis_by_id(&st, &user.sekolah_id, f.jenis_tagihan_id.trim()).await {
        Some(j) => j,
        None => return redirect_to("/keuangan/tagihan?msg=Jenis+tagihan+tidak+ditemukan"),
    };
    if f.periode.trim().is_empty() {
        return redirect_to("/keuangan/tagihan?msg=Periode+wajib+diisi+(mis.+2026-07)");
    }
    let mut binds: Vec<BV> = vec![BV::S(user.sekolah_id.clone())];
    let mut conds: Vec<String> = vec!["sekolah_id = $1".to_string(), "status = 'Aktif'".to_string()];
    if !f.jurusan_id.trim().is_empty() {
        binds.push(BV::S(f.jurusan_id.trim().to_string()));
        conds.push(format!("jurusan_id = ${}", binds.len()));
    }
    if let Some(t) = parse_opt_i64(&f.tingkat) {
        binds.push(BV::I(t));
        conds.push(format!("tingkat = ${}", binds.len()));
    }
    let sql = format!(
        "SELECT id FROM siswa WHERE {} ORDER BY nama",
        conds.join(" AND ")
    );
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let (ta_id, _) = ta_aktif_pub(&st, &user).await;
    let mut dibuat = 0i64;
    let mut dilewati = 0i64;
    for r in &rows {
        let sid = crate::db::col_s(r, "id");
        let dup = sqlx::query(&st.db.q(
            "SELECT COUNT(*) AS c FROM tagihan WHERE siswa_id = $1 AND jenis_tagihan_id = $2 AND periode = $3",
        ))
        .bind(&sid)
        .bind(&jenis.id)
        .bind(f.periode.trim())
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
        if dup.into_iter().next().map(|x| col_i(&x, "c")).unwrap_or(0) > 0 {
            dilewati += 1;
            continue;
        }
        insert_tagihan(
            &st,
            &user,
            Some(sid),
            None,
            &jenis,
            ta_id.clone(),
            f.periode.trim(),
            non_empty(&f.jatuh_tempo),
            "massal",
        )
        .await;
        dibuat += 1;
    }
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tagihan_massal", "tagihan", "", &format!("{} dibuat, {} dilewati", dibuat, dilewati)).await;
    redirect_to(&format!(
        "/keuangan/tagihan?msg=Massal+selesai:+{}+tagihan+dibuat,+{}+dilewati.",
        dibuat, dilewati
    ))
}

// ---------- Pembayaran ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BayarForm {
    pub jumlah: String,
    pub metode: String,
    pub bukti_nomor: String,
    pub dibayar_oleh: String,
    pub keterangan: String,
}

pub async fn bayar_manual(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<BayarForm>,
) -> Response {
    if !can_manage(&user) {
        return forbidden();
    }
    let jumlah = parse_rupiah(&f.jumlah).unwrap_or(0);
    if jumlah <= 0 {
        return redirect_to("/keuangan/tagihan?msg=Jumlah+pembayaran+tidak+valid");
    }
    let trows = sqlx::query(&st.db.q(
        "SELECT status FROM tagihan WHERE id = $1 AND sekolah_id = $2",
    ))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    match trows.into_iter().next() {
        Some(r) if crate::db::col_s(&r, "status") == "Lunas" => {
            return redirect_to("/keuangan/tagihan?msg=Tagihan+sudah+lunas");
        }
        Some(_) => {}
        None => return err_response(StatusCode::NOT_FOUND, "Tagihan tidak ditemukan."),
    }
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO pembayaran (id, sekolah_id, tagihan_id, jumlah, metode, kanal, gateway_ref, bukti_nomor, dibayar_oleh, keterangan, status, dicatat_oleh_user, dicatat_oleh_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&id)
    .bind(jumlah)
    .bind(non_empty(&f.metode).unwrap_or_else(|| "Tunai".to_string()))
    .bind("manual")
    .bind(Option::<String>::None)
    .bind(non_empty(&f.bukti_nomor))
    .bind(non_empty(&f.dibayar_oleh))
    .bind(non_empty(&f.keterangan))
    .bind("Menunggu Verifikasi")
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "catat_pembayaran", "pembayaran", &id, &format_rupiah(jumlah)).await;
    super::notify_role(&st.db, &user.sekolah_id, "bendahara", "Pembayaran menunggu verifikasi", &format!("Pembayaran {} menunggu verifikasi bendahara.", format_rupiah(jumlah))).await;
    redirect_to("/keuangan/pembayaran?msg=Pembayaran+dicatat+dan+menunggu+verifikasi+bendahara")
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GatewayForm {
    pub metode: String,
}

pub async fn bayar_gateway(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Form(f): Form<GatewayForm>,
) -> Response {
    let trows = sqlx::query(&st.db.q(&format!(
        "{} WHERE t.id = $1 AND t.sekolah_id = $2",
        TAGIHAN_SELECT
    )))
    .bind(&id)
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let t = match trows.into_iter().next() {
        Some(r) => Tagihan::from_row(&r),
        None => return err_response(StatusCode::NOT_FOUND, "Tagihan tidak ditemukan."),
    };
    // Fase 5: siswa/orang tua pemilik tagihan boleh membuat transaksi gateway-nya sendiri.
    let owner_ok = if user.role == "siswa" {
        !t.siswa_id.is_empty() && user.siswa_id.as_deref() == Some(t.siswa_id.as_str())
    } else if user.role == "orang_tua" {
        let primary = !t.siswa_id.is_empty()
            && user.siswa_id.as_deref() == Some(t.siswa_id.as_str());
        if primary {
            true
        } else {
            let rrows = sqlx::query(&st.db.q(
                "SELECT COUNT(*) AS c FROM relasi_orang_tua WHERE user_id = $1 AND siswa_id = $2",
            ))
            .bind(&user.user_id)
            .bind(&t.siswa_id)
            .fetch_all(&st.db.pool)
            .await
            .unwrap_or_default();
            rrows.into_iter().next().map(|r| col_i(&r, "c") > 0).unwrap_or(false)
        }
    } else {
        false
    };
    if !(can_manage(&user) || owner_ok) {
        return forbidden();
    }
    if t.status == "Lunas" {
        return redirect_to("/keuangan/tagihan?msg=Tagihan+sudah+lunas");
    }
    let sisa = (t.nominal - t.dibayar).max(0);
    let metode = {
        let m = f.metode.trim().to_uppercase();
        if m == "QRIS" { "QRIS".to_string() } else { "VA".to_string() }
    };
    let refcode = format!(
        "GW{}-{}",
        chrono::Utc::now().format("%Y%m"),
        &new_id().replace('-', "")[..8]
    );
    let _ = sqlx::query(&st.db.q(
        "INSERT INTO pembayaran (id, sekolah_id, tagihan_id, jumlah, metode, kanal, gateway_ref, bukti_nomor, dibayar_oleh, keterangan, status, dicatat_oleh_user, dicatat_oleh_nama, created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    ))
    .bind(new_id())
    .bind(&user.sekolah_id)
    .bind(&id)
    .bind(sisa)
    .bind(&metode)
    .bind("gateway")
    .bind(&refcode)
    .bind(Option::<String>::None)
    .bind(&user.nama)
    .bind("Pembayaran gateway (menunggu callback provider)")
    .bind("Menunggu Verifikasi")
    .bind(&user.user_id)
    .bind(&user.nama)
    .bind(now_str())
    .execute(&st.db.pool)
    .await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "bayar_gateway", "pembayaran", &id, &refcode).await;
    redirect_to(&format!(
        "/keuangan/pembayaran?msg=Transaksi+gateway+dibuat.+Ref:+{}+(callback+provider+akan+memverifikasi)",
        refcode
    ))
}

pub async fn pembayaran_page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let f_status = params.get("status").cloned().unwrap_or_default();
    let (sql, binds): (String, Vec<BV>) = if f_status.is_empty() {
        (
            format!(
                "{} WHERE p.sekolah_id = $1 ORDER BY p.created_at DESC LIMIT 200",
                PEMBAYARAN_SELECT
            ),
            vec![BV::S(user.sekolah_id.clone())],
        )
    } else {
        (
            format!(
                "{} WHERE p.sekolah_id = $1 AND p.status = $2 ORDER BY p.created_at DESC LIMIT 200",
                PEMBAYARAN_SELECT
            ),
            vec![BV::S(user.sekolah_id.clone()), BV::S(f_status.clone())],
        )
    };
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let items: Vec<PembayaranView> = rows
        .iter()
        .map(|r| pembayaran_view(&Pembayaran::from_row(r), &user))
        .collect();
    html_response(KeuanganPembayaranTemplate {
        shell: shell_for(&st.db, &user, "Pembayaran & Verifikasi", flash_of(&params)).await,
        rows: items,
        f_status,
    })
}

async fn load_pembayaran(st: &AppState, sekolah_id: &str, id: &str) -> Option<Pembayaran> {
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE p.id = $1 AND p.sekolah_id = $2",
        PEMBAYARAN_SELECT
    )))
    .bind(id)
    .bind(sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    rows.into_iter().next().map(|r| Pembayaran::from_row(&r))
}

pub async fn verifikasi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let p = match load_pembayaran(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pembayaran tidak ditemukan."),
    };
    if p.status != "Menunggu Verifikasi" {
        return redirect_to("/keuangan/pembayaran?msg=Pembayaran+ini+sudah+diproses");
    }
    if p.dicatat_oleh_user == user.user_id {
        return redirect_to("/keuangan/pembayaran?msg=Tidak+dapat+memverifikasi+pembayaran+sendiri+(segregation+of+duties)");
    }
    if !can_verify(&user, &p) {
        return forbidden();
    }
    // Nomor kuitansi memakai sekolah pengguna (relasi tagihan sudah tervalidasi).
    let nomor = next_kuitansi(&st.db, &user.sekolah_id).await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE pembayaran SET status = 'Terverifikasi', nomor_kuitansi = $1, diverifikasi_oleh = $2, verified_at = $3 WHERE id = $4",
    ))
    .bind(&nomor)
    .bind(&user.user_id)
    .bind(now_str())
    .bind(&p.id)
    .execute(&st.db.pool)
    .await;
    recompute_tagihan(&st.db, &p.tagihan_id).await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "verifikasi_pembayaran", "pembayaran", &p.id, &nomor).await;
    if !p.dicatat_oleh_user.is_empty() {
        super::notify(&st.db, &user.sekolah_id, &p.dicatat_oleh_user, "Pembayaran terverifikasi", &format!("Pembayaran {} terverifikasi dengan kuitansi {}.", format_rupiah(p.jumlah), nomor)).await;
    }
    redirect_to(&format!("/keuangan/pembayaran?msg=Pembayaran+terverifikasi.+Kuitansi+{}", nomor))
}

pub async fn tolak_pembayaran(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let p = match load_pembayaran(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pembayaran tidak ditemukan."),
    };
    if p.status != "Menunggu Verifikasi" {
        return redirect_to("/keuangan/pembayaran?msg=Pembayaran+ini+sudah+diproses");
    }
    if p.dicatat_oleh_user == user.user_id {
        return redirect_to("/keuangan/pembayaran?msg=Tidak+dapat+memproses+pembayaran+sendiri");
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE pembayaran SET status = 'Ditolak', diverifikasi_oleh = $1, verified_at = $2 WHERE id = $3",
    ))
    .bind(&user.user_id)
    .bind(now_str())
    .bind(&p.id)
    .execute(&st.db.pool)
    .await;
    recompute_tagihan(&st.db, &p.tagihan_id).await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "tolak_pembayaran", "pembayaran", &p.id, "").await;
    redirect_to("/keuangan/pembayaran?msg=Pembayaran+ditolak")
}

pub async fn kembalikan(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !user.is_kepsek() {
        return forbidden();
    }
    let p = match load_pembayaran(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pembayaran tidak ditemukan."),
    };
    if p.status != "Terverifikasi" {
        return redirect_to("/keuangan/pembayaran?msg=Hanya+pembayaran+terverifikasi+yang+dapat+dikembalikan");
    }
    let _ = sqlx::query(&st.db.q(
        "UPDATE pembayaran SET status = 'Dikembalikan' WHERE id = $1",
    ))
    .bind(&p.id)
    .execute(&st.db.pool)
    .await;
    recompute_tagihan(&st.db, &p.tagihan_id).await;
    audit(&st.db, &user.sekolah_id, &user.user_id, &user.nama, "refund_pembayaran", "pembayaran", &p.id, &p.nomor_kuitansi).await;
    redirect_to("/keuangan/pembayaran?msg=Pembayaran+ditandai+dikembalikan+(refund)")
}

pub async fn kuitansi(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let p = match load_pembayaran(&st, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => return err_response(StatusCode::NOT_FOUND, "Pembayaran tidak ditemukan."),
    };
    if p.status != "Terverifikasi" {
        return err_response(StatusCode::BAD_REQUEST, "Kuitansi hanya untuk pembayaran terverifikasi.");
    }
    let trows = sqlx::query(&st.db.q(&format!(
        "{} WHERE t.id = $1",
        TAGIHAN_SELECT
    )))
    .bind(&p.tagihan_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let t = trows.into_iter().next().map(|r| Tagihan::from_row(&r));
    html_response(KuitansiTemplate {
        sekolah: load_sekolah(&st.db, &user.sekolah_id).await,
        p: pembayaran_view(&p, &user),
        jenis_nama: p.jenis_nama.clone(),
        periode: t.as_ref().map(|x| x.periode.clone()).unwrap_or_default(),
        tanggal_cetak: crate::db::today_str(),
    })
}

pub async fn export_csv(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    if !can_view(&user) {
        return forbidden();
    }
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE t.sekolah_id = $1 ORDER BY t.created_at DESC LIMIT 5000",
        TAGIHAN_SELECT
    )))
    .bind(&user.sekolah_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let esc = |s: &str| -> String {
        if s.contains(',') || s.contains('"') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = String::from("siswa,nomor_induk,pendaftar,jenis,periode,nominal,dibayar,sisa,status,jatuh_tempo\n");
    for r in &rows {
        let t = Tagihan::from_row(r);
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            esc(&t.siswa_nama),
            esc(&t.nomor_induk),
            esc(&t.pendaftar_nama),
            esc(&t.jenis_nama),
            esc(&t.periode),
            t.nominal,
            t.dibayar,
            (t.nominal - t.dibayar).max(0),
            esc(&t.status),
            esc(&t.jatuh_tempo),
        ));
    }
    let mut resp = Response::new(Body::from(out));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_static("attachment; filename=\"ekspor-tagihan.csv\""),
    );
    resp.into_response()
}

// ---------- Webhook payment gateway ----------

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn verify_signature(secret: &str, body: &[u8], signature_hex: &str) -> bool {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(body);
    let expected = hex_encode(&mac.finalize().into_bytes());
    expected.eq_ignore_ascii_case(signature_hex.trim())
}

pub async fn webhook(
    State(st): State<Arc<AppState>>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let bytes = match axum::body::to_bytes(body, 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"ok": false, "error": "body"})),
            )
                .into_response()
        }
    };
    let secret = std::env::var("PAYMENT_WEBHOOK_SECRET").unwrap_or_default();
    if !secret.is_empty() {
        let sig = headers
            .get("x-signature")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if sig.is_empty() || !verify_signature(&secret, &bytes, sig) {
            return (
                StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({"ok": false, "error": "signature"})),
            )
                .into_response();
        }
    }
    let payload: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"ok": false, "error": "json"})),
            )
                .into_response()
        }
    };
    let get_str = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(v) = payload.get(k).and_then(|x| x.as_str()) {
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
        String::new()
    };
    let refcode = get_str(&["gateway_ref", "reference", "ref", "external_id"]);
    let status = get_str(&["status", "transaction_status"]).to_lowercase();
    if refcode.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"ok": false, "error": "gateway_ref kosong"})),
        )
            .into_response();
    }
    let paid = ["paid", "lunas", "settlement", "capture", "success", "berhasil"]
        .contains(&status.as_str());
    if !paid {
        return axum::Json(serde_json::json!({"ok": true, "ignored": true})).into_response();
    }
    let rows = sqlx::query(&st.db.q(&format!(
        "{} WHERE p.gateway_ref = $1 AND p.kanal = 'gateway'",
        PEMBAYARAN_SELECT
    )))
    .bind(&refcode)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let p = match rows.into_iter().next().map(|r| Pembayaran::from_row(&r)) {
        Some(v) => v,
        None => {
            return (
                StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({"ok": false, "error": "ref tidak ditemukan"})),
            )
                .into_response()
        }
    };
    if p.status != "Menunggu Verifikasi" {
        return axum::Json(serde_json::json!({"ok": true, "already": true})).into_response();
    }
    let trows = sqlx::query(&st.db.q("SELECT sekolah_id FROM tagihan WHERE id = $1"))
        .bind(&p.tagihan_id)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let sekolah_id = trows
        .into_iter()
        .next()
        .map(|r| crate::db::col_s(&r, "sekolah_id"))
        .unwrap_or_default();
    let nomor = next_kuitansi(&st.db, &sekolah_id).await;
    let _ = sqlx::query(&st.db.q(
        "UPDATE pembayaran SET status = 'Terverifikasi', nomor_kuitansi = $1, diverifikasi_oleh = $2, verified_at = $3 WHERE id = $4",
    ))
    .bind(&nomor)
    .bind(&format!("gateway:{}", provider))
    .bind(now_str())
    .bind(&p.id)
    .execute(&st.db.pool)
    .await;
    recompute_tagihan(&st.db, &p.tagihan_id).await;
    audit(&st.db, &sekolah_id, "", &format!("gateway:{}", provider), "webhook_terverifikasi", "pembayaran", &p.id, &nomor).await;
    axum::Json(serde_json::json!({"ok": true, "kuitansi": nomor})).into_response()
}
