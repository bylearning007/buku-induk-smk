use super::{flash_of, html_response, redirect_to};
use crate::auth::AuthUser;
use crate::views::{shell_for, NotifikasiTemplate, NotifikasiView};
use crate::AppState;
use axum::extract::{Extension, Path, Query, State};
use axum::response::Response;
use std::collections::HashMap;
use std::sync::Arc;

pub async fn page(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let rows = sqlx::query(&st.db.q(
        "SELECT * FROM notifications WHERE user_id = $1 ORDER BY dibaca ASC, created_at DESC LIMIT 100",
    ))
    .bind(&user.user_id)
    .fetch_all(&st.db.pool)
    .await
    .unwrap_or_default();
    let items: Vec<NotifikasiView> = rows
        .iter()
        .map(|r| NotifikasiView {
            id: crate::db::col_s(r, "id"),
            judul: crate::db::col_s(r, "judul"),
            pesan: crate::db::col_s(r, "pesan"),
            dibaca: crate::db::col_i(r, "dibaca") != 0,
            created_at: crate::db::col_s(r, "created_at"),
        })
        .collect();
    html_response(NotifikasiTemplate {
        shell: shell_for(&st.db, &user, "Notifikasi", flash_of(&params)).await,
        rows: items,
    })
}

pub async fn baca(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Response {
    let _ = sqlx::query(&st.db.q(
        "UPDATE notifications SET dibaca = 1 WHERE id = $1 AND user_id = $2",
    ))
    .bind(&id)
    .bind(&user.user_id)
    .execute(&st.db.pool)
    .await;
    redirect_to("/notifikasi")
}

pub async fn baca_semua(
    State(st): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    let _ = sqlx::query(&st.db.q(
        "UPDATE notifications SET dibaca = 1 WHERE user_id = $1 AND dibaca = 0",
    ))
    .bind(&user.user_id)
    .execute(&st.db.pool)
    .await;
    redirect_to("/notifikasi")
}
