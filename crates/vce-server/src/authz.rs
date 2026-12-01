use crate::db::{AppOptions, ExamRecord, UserRecord};

/// Result of a centralized authorization decision.
/// Future evolutions (course enrollments, time-limited bundles, cohorts) live solely here.
#[derive(Debug, Clone)]
pub struct AccessDecision {
    pub allowed: bool,
    pub reason: Option<String>,
}

impl AccessDecision {
    pub fn allow() -> Self {
        Self {
            allowed: true,
            reason: None,
        }
    }

    pub fn deny(reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            reason: Some(reason.into()),
        }
    }
}

/// Centralized policy check for whether a caller (Admin Local, logged-in User, or Guest)
/// can view details of and start a given exam.
pub fn authorize_exam_access(
    exam: &ExamRecord,
    user: Option<&UserRecord>,
    is_admin: bool,
    opts: &AppOptions,
) -> AccessDecision {
    // Admin Local always bypasses OAuth/login/access_mode restrictions (resilience fallback).
    if is_admin {
        return AccessDecision::allow();
    }
    if !exam.enabled {
        return AccessDecision::deny("This exam is currently disabled by administrator");
    }
    if let Some(u) = user {
        if !u.is_active {
            return AccessDecision::deny("Your account has been suspended by administrator");
        }
    }

    match exam.access_mode.as_str() {
        "public" => AccessDecision::allow(),
        "restricted" => match user {
            None => AccessDecision::deny("Vui lòng đăng nhập để truy cập bộ đề giới hạn này"),
            Some(u) if u.role == "vip" || u.role == "admin" => AccessDecision::allow(),
            Some(_) => AccessDecision::deny("Bộ đề này chỉ dành cho tài khoản VIP / đã cấp quyền"),
        },
        // Default: "login_required"
        _ => {
            if !opts.require_user_login || user.is_some() {
                AccessDecision::allow()
            } else {
                AccessDecision::deny("Vui lòng đăng nhập để bắt đầu làm bài")
            }
        }
    }
}
