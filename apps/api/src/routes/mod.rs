mod admin;
mod agent;
mod companions;
mod directions;
mod health;
mod itineraries;
mod messages;
mod notebook;
mod plans;
mod posts;
mod sessions;
mod travel_profile;
mod trips;
mod weather;

use axum::{
    Router,
    routing::{delete, get, post, put},
};

use crate::AppState;

pub(crate) use agent::TURN_TIMEOUT;

/// Gắn route của từng tính năng tại đây (places, itineraries, groups, ...).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .route(
            "/plans/{plan_id}",
            get(plans::get_plan).fallback(plans::read_method_not_allowed),
        )
        .route(
            "/plans/{plan_id}/save",
            post(plans::save_plan).fallback(plans::method_not_allowed),
        )
        // Bài đăng: docs/contract/posts.md.
        .route(
            "/posts",
            get(posts::list)
                .post(posts::create)
                .fallback(|| posts::method_not_allowed("GET, HEAD, POST")),
        )
        .route(
            "/posts/mentioned-places",
            get(posts::mentioned_places).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/posts/{post_id}",
            delete(posts::delete).fallback(|| posts::method_not_allowed("DELETE")),
        )
        .route(
            "/posts/{post_id}/like",
            put(posts::like)
                .delete(posts::unlike)
                .fallback(|| posts::method_not_allowed("PUT, DELETE")),
        )
        .route(
            "/posts/{post_id}/comments",
            post(posts::comment).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/comments/{comment_id}",
            delete(posts::delete_comment).fallback(|| posts::method_not_allowed("DELETE")),
        )
        .route(
            "/me",
            get(posts::me)
                .patch(posts::update_me)
                .fallback(|| posts::method_not_allowed("GET, HEAD, PATCH")),
        )
        // Quản trị và đơn doanh nghiệp: docs/contract/admin.md.
        .route(
            "/me/business-application",
            get(admin::my_application)
                .post(admin::apply)
                .fallback(|| posts::method_not_allowed("GET, HEAD, POST")),
        )
        .route(
            "/admin/overview",
            get(admin::overview).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/posts",
            get(admin::posts).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/posts/{post_id}/review",
            post(admin::review_post).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/admin/business-applications",
            get(admin::applications).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/business-applications/{application_id}/review",
            post(admin::review_application).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/admin/businesses",
            get(admin::businesses).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/users/{user_id}/business",
            put(admin::set_business).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/admin/users/{user_id}/companion-visibility",
            put(admin::set_companion_visibility).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/admin/reports",
            get(admin::reports).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/reports/{report_id}/review",
            post(admin::review_report).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/admin/agent-conversations",
            get(admin::agent_conversations).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/agent-conversations/{conversation_id}",
            get(admin::agent_conversation).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/agent-metrics",
            get(admin::agent_metrics).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/alerts",
            get(admin::alerts).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/plan-sessions",
            get(admin::plan_sessions).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/logs",
            get(admin::logs).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/places/{place_id}/reports",
            post(admin::report_place).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/admin/place-reports",
            get(admin::place_reports).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/admin/place-reports/{report_id}/review",
            post(admin::review_place_report).fallback(|| posts::method_not_allowed("POST")),
        )
        // Hồ sơ du lịch: docs/contract/travel-profile.md.
        .route(
            "/me/travel-profile",
            get(travel_profile::read)
                .put(travel_profile::replace)
                .fallback(|| posts::method_not_allowed("GET, HEAD, PUT")),
        )
        // Agent lập lịch: docs/contract/agent.md.
        .route(
            "/agent/suggest",
            post(agent::suggest).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/agent/schedule",
            post(agent::schedule).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/agent/conversations",
            get(agent::conversations).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/agent/conversations/{id}",
            get(agent::conversation).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        // Nhóm đi chơi: docs/contract/trips.md. `/trips/join` là đoạn cố định nên thắng
        // `/trips/{trip_id}`.
        .route(
            "/trips",
            get(trips::list)
                .post(trips::create)
                .fallback(|| posts::method_not_allowed("GET, HEAD, POST")),
        )
        .route(
            "/trips/join",
            post(trips::join).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/trips/{trip_id}",
            get(trips::read)
                .patch(trips::update)
                .delete(trips::delete)
                .fallback(|| posts::method_not_allowed("GET, HEAD, PATCH, DELETE")),
        )
        .route(
            "/trips/{trip_id}/members/{user_id}",
            delete(trips::remove_member).fallback(|| posts::method_not_allowed("DELETE")),
        )
        .route(
            "/trips/{trip_id}/owner",
            put(trips::transfer).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/trips/{trip_id}/members/{user_id}/cap",
            put(trips::set_cap).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/trips/{trip_id}/invite",
            post(trips::new_invite).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/trips/{trip_id}/itineraries",
            get(itineraries::list_trip).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        // Lịch trình đã lưu: docs/contract/itineraries.md.
        .route(
            "/itineraries/check",
            post(itineraries::check).fallback(|| posts::method_not_allowed("POST")),
        )
        .route(
            "/itineraries",
            get(itineraries::list)
                .post(itineraries::create)
                .fallback(|| posts::method_not_allowed("GET, HEAD, POST")),
        )
        .route(
            "/itineraries/{id}",
            get(itineraries::read)
                .put(itineraries::replace)
                .delete(itineraries::delete)
                .fallback(|| posts::method_not_allowed("GET, HEAD, PUT, DELETE")),
        )
        // Phiên lập lịch: docs/contract/itineraries.md 4.8.
        .route(
            "/plan-sessions",
            post(sessions::open).fallback(|| posts::method_not_allowed("POST")),
        )
        // Sổ địa điểm: docs/contract/notebook.md.
        .route(
            "/me/notebook",
            get(notebook::read).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/me/saved-places/{place_id}",
            put(notebook::save)
                .delete(notebook::unsave)
                .fallback(|| posts::method_not_allowed("PUT, DELETE")),
        )
        .route(
            "/me/visits/{place_id}",
            put(notebook::check_in).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/me/visits/{place_id}/review",
            put(notebook::review).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/places/{place_id}/reviews",
            get(notebook::place_reviews).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        // Tìm bạn đồng hành: docs/contract/companions.md.
        .route(
            "/me/companion",
            put(companions::set_public).fallback(|| posts::method_not_allowed("PUT")),
        )
        .route(
            "/companions/suggestions",
            get(companions::suggestions).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/companions/search",
            get(companions::search).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/me/blocks",
            get(companions::blocks).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/me/blocks/{user_id}",
            put(companions::block)
                .delete(companions::unblock)
                .fallback(|| posts::method_not_allowed("PUT, DELETE")),
        )
        .route(
            "/me/reports/{user_id}",
            put(companions::report).fallback(|| posts::method_not_allowed("PUT")),
        )
        // Nhắn tin 1-1: docs/contract/messages.md.
        .route(
            "/messages",
            get(messages::conversations).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        .route(
            "/messages/{user_id}",
            get(messages::thread)
                .post(messages::send)
                .fallback(|| posts::method_not_allowed("GET, HEAD, POST")),
        )
        .route(
            "/messages/{user_id}/trip-invite",
            post(messages::invite).fallback(|| posts::method_not_allowed("POST")),
        )
        // Thời tiết: docs/contract/weather.md.
        .route(
            "/weather",
            get(weather::weather).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
        // Đường đi giữa các điểm: docs/contract/directions.md.
        .route(
            "/directions",
            get(directions::directions).fallback(|| posts::method_not_allowed("GET, HEAD")),
        )
}
