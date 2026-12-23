//! RFC 9457 problem details. `ProblemType::ALL` is the table of `docs/contract/save-plan.md`,
//! `ProblemType::POSTS` the table of `docs/contract/posts.md`, `ProblemType::AGENT` the table of
//! `docs/contract/agent.md` and `ProblemType::TRAVEL_PROFILE` the table of
//! `docs/contract/travel-profile.md` and `ProblemType::WEATHER` the table of
//! `docs/contract/weather.md`, `ProblemType::TRIPS` the table of `docs/contract/trips.md`,
//! `ProblemType::ITINERARIES` the table of `docs/contract/itineraries.md`,
//! `ProblemType::NOTEBOOK` the table of `docs/contract/notebook.md`,
//! `ProblemType::DIRECTIONS` the table of `docs/contract/directions.md`,
//! `ProblemType::COMPANIONS` the table of `docs/contract/companions.md`,
//! `ProblemType::MESSAGES` the table of `docs/contract/messages.md` and
//! `ProblemType::ADMIN` the table of `docs/contract/admin.md`; the contract tests
//! (`tests/*_contract.rs`) fail if code
//! and file drift.

use axum::{
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

/// Prefix of every problem `type`. `.example` is reserved (RFC 2606): the URI names
/// the problem, it is not meant to be fetched.
pub const TYPE_BASE: &str = "https://atp.example/problems/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemType {
    InvalidJson,
    Validation,
    IdempotencyKeyMissing,
    Unauthenticated,
    NotPlanOwner,
    PlanNotFound,
    VersionConflict,
    UnsupportedMediaType,
    MethodNotAllowed,
    BodyTooLarge,
    PlanRejected,
    IdempotencyKeyReused,
    Internal,
    NotVerifiedBusiness,
    NotPostAuthor,
    NotCommentAuthor,
    PostNotFound,
    CommentNotFound,
    ProfileNotFound,
    DatabaseUnavailable,
    AgentFailed,
    AgentUnavailable,
    ConversationNotFound,
    /// docs/contract/agent.md step 6a: a turn of the conversation is still running.
    TurnInProgress,
    WeatherUnavailable,
    NotTripOwner,
    NotOwnCap,
    TripNotFound,
    InviteNotFound,
    TripFull,
    InviteExpired,
    /// docs/contract/trips.md 4.8, 4.9: the named user is not a member of the trip.
    MemberNotFound,
    /// docs/contract/trips.md 4.8: the owner tried to leave their own trip.
    OwnerCannotLeave,
    ItineraryNotFound,
    /// docs/contract/itineraries.md 4.5: the body's `version` is not the stored one.
    ItineraryConflict,
    PlaceNotFound,
    CheckinRequired,
    DirectionsUnavailable,
    EndpointRetired,
    /// docs/contract/messages.md section 1: the caller may not message this user.
    RecipientNotFound,
    /// docs/contract/admin.md section 2 step 2: `/admin/*` for a caller who is not an admin.
    NotAdmin,
    ApplicationNotFound,
    ReportNotFound,
    /// docs/contract/admin.md: the post, application or report is no longer waiting.
    AlreadyReviewed,
    ApplicationPending,
    AlreadyVerifiedBusiness,
}

impl ProblemType {
    /// The problems of `docs/contract/save-plan.md`, the retired save's `endpoint-retired`
    /// (section 0) included.
    pub const ALL: [ProblemType; 14] = [
        Self::InvalidJson,
        Self::Validation,
        Self::IdempotencyKeyMissing,
        Self::Unauthenticated,
        Self::NotPlanOwner,
        Self::PlanNotFound,
        Self::VersionConflict,
        Self::UnsupportedMediaType,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::PlanRejected,
        Self::IdempotencyKeyReused,
        Self::Internal,
        Self::EndpointRetired,
    ];

    /// The problems of `docs/contract/posts.md`.
    pub const POSTS: [ProblemType; 14] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::NotVerifiedBusiness,
        Self::NotPostAuthor,
        Self::NotCommentAuthor,
        Self::PostNotFound,
        Self::CommentNotFound,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/agent.md`.
    pub const AGENT: [ProblemType; 13] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::AgentFailed,
        Self::AgentUnavailable,
        Self::DatabaseUnavailable,
        Self::ConversationNotFound,
        Self::TripNotFound,
        Self::TurnInProgress,
    ];

    /// The problems of `docs/contract/travel-profile.md`.
    pub const TRAVEL_PROFILE: [ProblemType; 9] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/weather.md`.
    pub const WEATHER: [ProblemType; 3] = [
        Self::MethodNotAllowed,
        Self::Internal,
        Self::WeatherUnavailable,
    ];

    /// The problems of `docs/contract/trips.md`.
    pub const TRIPS: [ProblemType; 17] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::NotTripOwner,
        Self::NotOwnCap,
        Self::TripNotFound,
        Self::ProfileNotFound,
        Self::InviteNotFound,
        Self::MemberNotFound,
        Self::MethodNotAllowed,
        Self::TripFull,
        Self::OwnerCannotLeave,
        Self::InviteExpired,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/itineraries.md`.
    pub const ITINERARIES: [ProblemType; 15] = [
        Self::InvalidJson,
        Self::Validation,
        Self::IdempotencyKeyMissing,
        Self::Unauthenticated,
        Self::ItineraryNotFound,
        Self::TripNotFound,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::ItineraryConflict,
        Self::PlanRejected,
        Self::IdempotencyKeyReused,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/notebook.md`.
    pub const NOTEBOOK: [ProblemType; 11] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::PlaceNotFound,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::CheckinRequired,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/directions.md`.
    pub const DIRECTIONS: [ProblemType; 7] = [
        Self::Validation,
        Self::Unauthenticated,
        Self::PlaceNotFound,
        Self::MethodNotAllowed,
        Self::Internal,
        Self::DatabaseUnavailable,
        Self::DirectionsUnavailable,
    ];

    /// The problems of `docs/contract/companions.md`.
    pub const COMPANIONS: [ProblemType; 9] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/messages.md`.
    pub const MESSAGES: [ProblemType; 13] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::ProfileNotFound,
        Self::RecipientNotFound,
        Self::TripNotFound,
        Self::MethodNotAllowed,
        Self::TripFull,
        Self::InviteExpired,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    /// The problems of `docs/contract/admin.md`.
    pub const ADMIN: [ProblemType; 18] = [
        Self::InvalidJson,
        Self::Validation,
        Self::Unauthenticated,
        Self::NotAdmin,
        Self::PostNotFound,
        Self::ApplicationNotFound,
        Self::ReportNotFound,
        Self::ConversationNotFound,
        Self::PlaceNotFound,
        Self::ProfileNotFound,
        Self::MethodNotAllowed,
        Self::AlreadyReviewed,
        Self::ApplicationPending,
        Self::AlreadyVerifiedBusiness,
        Self::BodyTooLarge,
        Self::UnsupportedMediaType,
        Self::Internal,
        Self::DatabaseUnavailable,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::InvalidJson => "invalid-json",
            Self::Validation => "validation",
            Self::IdempotencyKeyMissing => "idempotency-key-missing",
            Self::Unauthenticated => "unauthenticated",
            Self::NotPlanOwner => "not-plan-owner",
            Self::PlanNotFound => "plan-not-found",
            Self::VersionConflict => "version-conflict",
            Self::UnsupportedMediaType => "unsupported-media-type",
            Self::MethodNotAllowed => "method-not-allowed",
            Self::BodyTooLarge => "body-too-large",
            Self::PlanRejected => "plan-rejected",
            Self::IdempotencyKeyReused => "idempotency-key-reused",
            Self::Internal => "internal",
            Self::EndpointRetired => "endpoint-retired",
            Self::NotVerifiedBusiness => "not-verified-business",
            Self::NotPostAuthor => "not-post-author",
            Self::NotCommentAuthor => "not-comment-author",
            Self::PostNotFound => "post-not-found",
            Self::CommentNotFound => "comment-not-found",
            Self::ProfileNotFound => "profile-not-found",
            Self::DatabaseUnavailable => "database-unavailable",
            Self::AgentFailed => "agent-failed",
            Self::AgentUnavailable => "agent-unavailable",
            Self::ConversationNotFound => "conversation-not-found",
            Self::TurnInProgress => "turn-in-progress",
            Self::WeatherUnavailable => "weather-unavailable",
            Self::NotTripOwner => "not-trip-owner",
            Self::NotOwnCap => "not-own-cap",
            Self::TripNotFound => "trip-not-found",
            Self::InviteNotFound => "invite-not-found",
            Self::TripFull => "trip-full",
            Self::MemberNotFound => "member-not-found",
            Self::OwnerCannotLeave => "owner-cannot-leave",
            Self::InviteExpired => "invite-expired",
            Self::ItineraryNotFound => "itinerary-not-found",
            Self::ItineraryConflict => "itinerary-conflict",
            Self::PlaceNotFound => "place-not-found",
            Self::CheckinRequired => "checkin-required",
            Self::DirectionsUnavailable => "directions-unavailable",
            Self::RecipientNotFound => "recipient-not-found",
            Self::NotAdmin => "not-admin",
            Self::ApplicationNotFound => "application-not-found",
            Self::ReportNotFound => "report-not-found",
            Self::AlreadyReviewed => "already-reviewed",
            Self::ApplicationPending => "application-pending",
            Self::AlreadyVerifiedBusiness => "already-verified-business",
        }
    }

    pub fn status(self) -> StatusCode {
        match self {
            Self::InvalidJson | Self::Validation | Self::IdempotencyKeyMissing => {
                StatusCode::BAD_REQUEST
            }
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::NotPlanOwner
            | Self::NotVerifiedBusiness
            | Self::NotPostAuthor
            | Self::NotCommentAuthor
            | Self::NotTripOwner
            | Self::NotOwnCap
            | Self::NotAdmin => StatusCode::FORBIDDEN,
            Self::PlanNotFound
            | Self::PostNotFound
            | Self::CommentNotFound
            | Self::ProfileNotFound
            | Self::ConversationNotFound
            | Self::TripNotFound
            | Self::InviteNotFound
            | Self::MemberNotFound
            | Self::ItineraryNotFound
            | Self::PlaceNotFound
            | Self::RecipientNotFound
            | Self::ApplicationNotFound
            | Self::ReportNotFound => StatusCode::NOT_FOUND,
            Self::VersionConflict
            | Self::ItineraryConflict
            | Self::TripFull
            | Self::OwnerCannotLeave
            | Self::CheckinRequired
            | Self::TurnInProgress
            | Self::AlreadyReviewed
            | Self::ApplicationPending
            | Self::AlreadyVerifiedBusiness => StatusCode::CONFLICT,
            Self::InviteExpired => StatusCode::GONE,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::PlanRejected | Self::IdempotencyKeyReused => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            Self::EndpointRetired => StatusCode::GONE,
            Self::AgentFailed => StatusCode::BAD_GATEWAY,
            Self::DatabaseUnavailable
            | Self::AgentUnavailable
            | Self::WeatherUnavailable
            | Self::DirectionsUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::InvalidJson => "Malformed JSON",
            Self::Validation => "Invalid request",
            Self::IdempotencyKeyMissing => "Idempotency-Key required",
            Self::Unauthenticated => "Authentication required",
            Self::NotPlanOwner => "Not the plan's creator",
            Self::PlanNotFound => "Plan not found",
            Self::VersionConflict => "Plan changed since review",
            Self::UnsupportedMediaType => "Unsupported media type",
            Self::MethodNotAllowed => "Method not allowed",
            Self::BodyTooLarge => "Request body too large",
            Self::PlanRejected => "Plan rejected by the validator",
            Self::IdempotencyKeyReused => "Idempotency-Key reused",
            Self::Internal => "Internal error",
            Self::EndpointRetired => "Endpoint retired",
            Self::NotVerifiedBusiness => "Not a verified business",
            Self::NotPostAuthor => "Not the post's author",
            Self::NotCommentAuthor => "Not the comment's author",
            Self::PostNotFound => "Post not found",
            Self::CommentNotFound => "Comment not found",
            Self::ProfileNotFound => "Profile not found",
            Self::DatabaseUnavailable => "Database unavailable",
            Self::AgentFailed => "The planning agent gave no usable answer",
            Self::AgentUnavailable => "The planning agent is unavailable",
            Self::ConversationNotFound => "Conversation not found",
            Self::TurnInProgress => "A turn of this conversation is still running",
            Self::WeatherUnavailable => "Weather unavailable",
            Self::NotTripOwner => "Not the trip's owner",
            Self::NotOwnCap => "Not your own cap",
            Self::TripNotFound => "Trip not found",
            Self::InviteNotFound => "Invite not found",
            Self::TripFull => "Trip is full",
            Self::MemberNotFound => "Member not found",
            Self::OwnerCannotLeave => "Owner cannot leave",
            Self::InviteExpired => "Invite expired",
            Self::ItineraryNotFound => "Itinerary not found",
            Self::ItineraryConflict => "Itinerary changed",
            Self::PlaceNotFound => "Place not found",
            Self::CheckinRequired => "Check-in required",
            Self::DirectionsUnavailable => "Directions unavailable",
            Self::RecipientNotFound => "Recipient not found",
            Self::NotAdmin => "Admin only",
            Self::ApplicationNotFound => "Business application not found",
            Self::ReportNotFound => "Report not found",
            Self::AlreadyReviewed => "Already reviewed",
            Self::ApplicationPending => "Application already pending",
            Self::AlreadyVerifiedBusiness => "Already a verified business",
        }
    }

    pub fn uri(self) -> String {
        format!("{TYPE_BASE}{}", self.slug())
    }
}

/// One problem occurrence. Extra members (`errors`, `violations`, ...) go in `extensions`.
#[derive(Debug, Clone)]
pub struct Problem {
    pub kind: ProblemType,
    pub detail: String,
    pub extensions: Map<String, Value>,
}

impl Problem {
    pub fn new(kind: ProblemType, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
            extensions: Map::new(),
        }
    }

    pub fn with(mut self, key: &str, value: Value) -> Self {
        self.extensions.insert(key.to_string(), value);
        self
    }

    /// The only 500 body clients ever see: no internal error text leaks out.
    pub fn internal() -> Self {
        Self::new(
            ProblemType::Internal,
            "The server could not complete the request. Try again later.",
        )
    }

    pub fn body(&self) -> Value {
        let mut body = json!({
            "type": self.kind.uri(),
            "title": self.kind.title(),
            "status": self.kind.status().as_u16(),
            "detail": self.detail,
        });
        let obj = body.as_object_mut().expect("problem body is an object");
        for (k, v) in &self.extensions {
            obj.insert(k.clone(), v.clone());
        }
        body
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = self.kind.status();
        let mut res = (status, self.body().to_string()).into_response();
        let headers = res.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if self.kind == ProblemType::Unauthenticated {
            headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        res
    }
}
