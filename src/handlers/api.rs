use super::{
    can_view_siswa, kelulusan_of, load_siswa, mutasi_of, orang_tua_of, pelanggaran_of, pkl_of,
    prestasi_of, ukk_of,
};
use super::BindAll;
use crate::auth::AuthUser;
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::collections::HashMap;
use std::sync::Arc;

pub async fn list_siswa(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let q = params.get("q").cloned().unwrap_or_default();
    let (sql, binds): (String, Vec<super::BV>) = if let Some(rombel) = user.scoped_rombel() {
        if q.trim().is_empty() {
            (
                "SELECT s.id, s.nomor_induk, s.nisn, s.nama, s.status, s.tahun_masuk, s.tingkat, \
                 j.nama AS jurusan_nama, r.nama AS rombel_nama FROM siswa s \
                 LEFT JOIN jurusan j ON j.id = s.jurusan_id LEFT JOIN rombel r ON r.id = s.rombel_id \
                 WHERE s.sekolah_id = $1 AND s.rombel_id = $2 ORDER BY s.nama LIMIT 100"
                    .to_string(),
                vec![super::BV::S(user.sekolah_id.clone()), super::BV::S(rombel)],
            )
        } else {
            let like = format!("%{}%", q.trim().to_lowercase());
            (
                "SELECT s.id, s.nomor_induk, s.nisn, s.nama, s.status, s.tahun_masuk, s.tingkat, \
                 j.nama AS jurusan_nama, r.nama AS rombel_nama FROM siswa s \
                 LEFT JOIN jurusan j ON j.id = s.jurusan_id LEFT JOIN rombel r ON r.id = s.rombel_id \
                 WHERE s.sekolah_id = $1 AND s.rombel_id = $2 AND (LOWER(s.nama) LIKE $3 OR LOWER(s.nisn) LIKE $4) \
                 ORDER BY s.nama LIMIT 100"
                    .to_string(),
                vec![
                    super::BV::S(user.sekolah_id.clone()),
                    super::BV::S(rombel),
                    super::BV::S(like.clone()),
                    super::BV::S(like),
                ],
            )
        }
    } else if q.trim().is_empty() {
        (
            "SELECT s.id, s.nomor_induk, s.nisn, s.nama, s.status, s.tahun_masuk, s.tingkat, \
             j.nama AS jurusan_nama, r.nama AS rombel_nama FROM siswa s \
             LEFT JOIN jurusan j ON j.id = s.jurusan_id LEFT JOIN rombel r ON r.id = s.rombel_id \
             WHERE s.sekolah_id = $1 ORDER BY s.nama LIMIT 100"
                .to_string(),
            vec![super::BV::S(user.sekolah_id.clone())],
        )
    } else {
        let like = format!("%{}%", q.trim().to_lowercase());
        (
            "SELECT s.id, s.nomor_induk, s.nisn, s.nama, s.status, s.tahun_masuk, s.tingkat, \
             j.nama AS jurusan_nama, r.nama AS rombel_nama FROM siswa s \
             LEFT JOIN jurusan j ON j.id = s.jurusan_id LEFT JOIN rombel r ON r.id = s.rombel_id \
             WHERE s.sekolah_id = $1 AND (LOWER(s.nama) LIKE $2 OR LOWER(s.nisn) LIKE $3 OR LOWER(s.nomor_induk) LIKE $4) \
             ORDER BY s.nama LIMIT 100"
                .to_string(),
            vec![
                super::BV::S(user.sekolah_id.clone()),
                super::BV::S(like.clone()),
                super::BV::S(like.clone()),
                super::BV::S(like),
            ],
        )
    };
    let rows = sqlx::query(&st.db.q(&sql))
        .with_args(&binds)
        .fetch_all(&st.db.pool)
        .await
        .unwrap_or_default();
    let data: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": crate::db::col_s(r, "id"),
                "nomor_induk": crate::db::col_s(r, "nomor_induk"),
                "nisn": crate::db::col_s(r, "nisn"),
                "nama": crate::db::col_s(r, "nama"),
                "status": crate::db::col_s(r, "status"),
                "tahun_masuk": crate::db::col_i(r, "tahun_masuk"),
                "tingkat": crate::db::col_i(r, "tingkat"),
                "jurusan": crate::db::col_s(r, "jurusan_nama"),
                "rombel": crate::db::col_s(r, "rombel_nama"),
            })
        })
        .collect();
    Json(serde_json::json!({ "data": data })).into_response()
}

pub async fn detail_siswa(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let s = match load_siswa(&st.db, &user.sekolah_id, &id).await {
        Some(v) => v,
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error": "Siswa tidak ditemukan"})),
            )
                .into_response()
        }
    };
    if !can_view_siswa(&user, &s) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error": "Akses ditolak"})),
        )
            .into_response();
    }
    let ortu = orang_tua_of(&st.db, &s.id).await;
    let prestasi = prestasi_of(&st.db, &s.id).await;
    let pelanggaran = pelanggaran_of(&st.db, &s.id).await;
    let pkl = pkl_of(&st.db, &s.id).await;
    let ukk = ukk_of(&st.db, &s.id).await;
    let mutasi = mutasi_of(&st.db, &s.id).await;
    let kelulusan = kelulusan_of(&st.db, &s.id).await;

    Json(serde_json::json!({
        "id": s.id,
        "nomor_induk": s.nomor_induk,
        "nis": s.nis,
        "nisn": s.nisn,
        "nama": s.nama,
        "tempat_lahir": s.tempat_lahir,
        "tanggal_lahir": s.tanggal_lahir,
        "jenis_kelamin": s.jenis_kelamin,
        "agama": s.agama,
        "alamat": s.alamat,
        "telepon": s.telepon,
        "email": s.email,
        "status": s.status,
        "status_awal": s.status_awal,
        "tanggal_masuk": s.tanggal_masuk,
        "tahun_masuk": s.tahun_masuk,
        "asal_sekolah": s.asal_sekolah,
        "jurusan": s.jurusan_nama,
        "rombel": s.rombel_nama,
        "tingkat": s.tingkat,
        "orang_tua": ortu.iter().map(|o| serde_json::json!({
            "hubungan": o.hubungan, "nama": o.nama, "pendidikan": o.pendidikan,
            "pekerjaan": o.pekerjaan, "penghasilan": o.penghasilan, "telepon": o.telepon
        })).collect::<Vec<_>>(),
        "prestasi": prestasi.iter().map(|p| serde_json::json!({
            "tanggal": p.tanggal, "nama": p.nama, "tingkat": p.tingkat
        })).collect::<Vec<_>>(),
        "pelanggaran": pelanggaran.iter().map(|p| serde_json::json!({
            "tanggal": p.tanggal, "jenis": p.jenis, "poin": p.poin, "sanksi": p.sanksi
        })).collect::<Vec<_>>(),
        "pkl": pkl.iter().map(|p| serde_json::json!({
            "industri": p.industri, "mulai": p.mulai, "selesai": p.selesai, "nilai": p.nilai
        })).collect::<Vec<_>>(),
        "ukk": ukk.iter().map(|u| serde_json::json!({
            "skema": u.skema, "hasil": u.hasil, "nomor_sertifikat": u.nomor_sertifikat
        })).collect::<Vec<_>>(),
        "mutasi": mutasi.iter().map(|m| serde_json::json!({
            "jenis": m.jenis, "tanggal": m.tanggal, "sekolah_lawan": m.sekolah_lawan, "alasan": m.alasan
        })).collect::<Vec<_>>(),
        "kelulusan": kelulusan.map(|k| serde_json::json!({
            "tahun": k.tahun, "nomor_ijazah": k.nomor_ijazah, "predikat": k.predikat, "tindak_lanjut": k.tindak_lanjut
        })),
    }))
    .into_response()
}
