use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction, postgres::PgPoolOptions};
use uuid::Uuid;

/// Trạng thái kết nối database, trả về trong `/health`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DbStatus {
    Connected,
    NotConfigured,
    Error,
}

/// Pool kết nối Postgres (Supabase) dùng chung cho cả app. Clone rẻ: bên trong là Arc.
#[derive(Clone)]
pub struct Db {
    pool: Option<PgPool>,
}

impl Db {
    /// Không có database: api vẫn chạy, `/health` báo `not_configured`. Dùng cho test.
    pub fn disabled() -> Self {
        Self { pool: None }
    }

    /// Tạo pool từ `DATABASE_URL`. Pool kết nối lười: api khởi động được cả khi
    /// database tạm thời không tới được, lỗi chỉ hiện ở `/health` và ở request dùng DB.
    /// URL sai định dạng thì trả lỗi ngay để api không chạy với cấu hình hỏng.
    pub fn connect(database_url: Option<&str>) -> anyhow::Result<Self> {
        let Some(url) = database_url else {
            tracing::warn!("DATABASE_URL chưa đặt — xem apps/api/.env.example");
            return Ok(Self::disabled());
        };
        let pool = PgPoolOptions::new()
            // Gói Free của Supabase giới hạn số kết nối, giữ pool nhỏ.
            .max_connections(5)
            // Database ở Sydney: mỗi lượt đi về ~260 ms, mở kết nối mới (TLS + đăng nhập) ~2 s.
            // Giữ sẵn 2 kết nối để request đầu sau lúc rảnh không phải chờ mở kết nối, và bỏ
            // lệnh ping trước mỗi lần mượn kết nối (thêm một lượt đi về cho mọi request).
            .min_connections(2)
            .test_before_acquire(false)
            .acquire_timeout(Duration::from_secs(3))
            .connect_lazy(url)
            .map_err(|err| anyhow::anyhow!("DATABASE_URL không hợp lệ: {err}"))?;
        Ok(Self { pool: Some(pool) })
    }

    /// Lấy pool để truy vấn trong handler; `None` nếu chưa cấu hình.
    pub fn pool(&self) -> Option<&PgPool> {
        self.pool.as_ref()
    }

    pub async fn ping(&self) -> DbStatus {
        let Some(pool) = &self.pool else {
            return DbStatus::NotConfigured;
        };
        match sqlx::query("SELECT 1").execute(pool).await {
            Ok(_) => DbStatus::Connected,
            Err(err) => {
                tracing::error!(%err, "ping database lỗi");
                DbStatus::Error
            }
        }
    }
}

/// A transaction acting as `user` (or as a guest): it first switches to the caller's Postgres
/// role (`authenticated` with the caller's id as `sub`, or `anon`), the way PostgREST does.
/// Both settings are local to the transaction, so the pooled connection is clean afterwards.
/// RLS and the column grants of `supabase/migrations/` then decide what the caller may do.
pub async fn begin_as(
    pool: &PgPool,
    user: Option<Uuid>,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let (role, claims) = match user {
        Some(u) => (
            "authenticated",
            json!({ "sub": u.to_string(), "role": "authenticated" }),
        ),
        None => ("anon", json!({ "role": "anon" })),
    };
    sqlx::query("select set_config('role', $1, true), set_config('request.jwt.claims', $2, true)")
        .bind(role)
        .bind(claims.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
