use reqwest::header::{HeaderMap, HeaderValue, COOKIE, USER_AGENT};
use reqwest::StatusCode;
use serde_json::json;
use serde_json::Value;
use std::sync::Mutex;
use tauri::{AppHandle, State};
use tauri_plugin_store::StoreExt;

const BASE_URL: &str = "https://api.vrchat.cloud/api/1";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const AUTH_STORE_FILE: &str = "auth.json";
const AUTH_TOKEN_KEY: &str = "auth_token";

pub struct AuthState(pub Mutex<Option<String>>);

pub fn load_persisted_auth_token(app: &AppHandle) -> Result<Option<String>, String> {
    let store = app.store(AUTH_STORE_FILE).map_err(|e| e.to_string())?;
    Ok(store
        .get(AUTH_TOKEN_KEY)
        .and_then(|value| value.as_str().map(str::to_owned)))
}

fn persist_auth_token(app: &AppHandle, token: &str) -> Result<(), String> {
    let store = app.store(AUTH_STORE_FILE).map_err(|e| e.to_string())?;
    store.set(AUTH_TOKEN_KEY.to_string(), json!(token));
    store.save().map_err(|e| e.to_string())
}

fn clear_persisted_auth_token(app: &AppHandle) -> Result<(), String> {
    let store = app.store(AUTH_STORE_FILE).map_err(|e| e.to_string())?;
    store.set(AUTH_TOKEN_KEY.to_string(), Value::Null);
    store.save().map_err(|e| e.to_string())
}

fn build_headers(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let cookie = format!("auth={}", token);
    headers.insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
    headers.insert(USER_AGENT, HeaderValue::from_static(UA));
    headers
}

const MAX_ERROR_DETAIL_LEN: usize = 500;

fn status_detail(status: StatusCode, body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return status.to_string();
    }

    // VRChat error responses look like {"error":{"message":"...","status_code":403}}
    let extracted = serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let message = extracted.unwrap_or_else(|| trimmed.to_string());
    let truncated: String = message.chars().take(MAX_ERROR_DETAIL_LEN).collect();
    format!("{} — {}", status, truncated)
}

async fn api_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    format!("API error: {}", status_detail(status, &body))
}

fn append_unique_notification(notifications: &mut Vec<Value>, notification: Value) {
    let id = notification.get("id").and_then(Value::as_str);
    let exists = id.is_some_and(|id| {
        notifications
            .iter()
            .any(|item| item.get("id").and_then(Value::as_str) == Some(id))
    });

    if !exists {
        notifications.push(notification);
    }
}

#[tauri::command]
pub async fn set_auth_token(
    app: AppHandle,
    state: State<'_, AuthState>,
    token: String,
) -> Result<(), String> {
    persist_auth_token(&app, &token)?;
    let mut auth = state.0.lock().map_err(|e| e.to_string())?;
    *auth = Some(token);
    Ok(())
}

#[tauri::command]
pub async fn clear_auth_token(app: AppHandle, state: State<'_, AuthState>) -> Result<(), String> {
    clear_persisted_auth_token(&app)?;
    let mut auth = state.0.lock().map_err(|e| e.to_string())?;
    *auth = None;
    Ok(())
}

#[tauri::command]
pub async fn get_auth_token(state: State<'_, AuthState>) -> Result<String, String> {
    let auth = state.0.lock().map_err(|e| e.to_string())?;
    auth.clone().ok_or_else(|| "Not authenticated".to_string())
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub async fn get_current_user(state: State<'_, AuthState>) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/auth/user", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_notifications(
    state: State<'_, AuthState>,
    notification_type: Option<String>,
    sent: Option<bool>,
    hidden: Option<bool>,
    offset: Option<u32>,
    n: Option<u32>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let mut notifications: Vec<Value> = Vec::new();

    let mut legacy_params: Vec<(&str, String)> = Vec::new();

    if let Some(value) = notification_type
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty() && value != "all")
    {
        legacy_params.push(("type", value));
    }

    if let Some(value) = sent {
        legacy_params.push(("sent", value.to_string()));
    }

    if let Some(value) = hidden {
        legacy_params.push(("hidden", value.to_string()));
    }

    if let Some(value) = offset {
        legacy_params.push(("offset", value.to_string()));
    }

    if let Some(value) = n {
        legacy_params.push(("n", value.to_string()));
    }

    let mut legacy_req = client
        .get(format!("{}/auth/user/notifications", BASE_URL))
        .headers(build_headers(&token));

    if !legacy_params.is_empty() {
        legacy_req = legacy_req.query(&legacy_params);
    }

    let legacy_resp = legacy_req.send().await.map_err(|e| e.to_string())?;

    let legacy_status = if legacy_resp.status().is_success() {
        let legacy_notifications = legacy_resp
            .json::<Vec<Value>>()
            .await
            .map_err(|e| e.to_string())?;
        for notification in legacy_notifications {
            append_unique_notification(&mut notifications, notification);
        }
        None
    } else {
        Some(legacy_resp.status())
    };

    let mut v2_req = client
        .get(format!("{}/notifications", BASE_URL))
        .headers(build_headers(&token));

    if let Some(value) = n {
        v2_req = v2_req.query(&[("limit", value.to_string())]);
    }

    let v2_resp = v2_req.send().await.map_err(|e| e.to_string())?;

    if v2_resp.status().is_success() {
        let v2_notifications = v2_resp
            .json::<Vec<Value>>()
            .await
            .map_err(|e| e.to_string())?;
        for notification in v2_notifications {
            append_unique_notification(&mut notifications, notification);
        }
    } else if let Some(status) = legacy_status {
        return Err(format!("{} (legacy: {})", api_error(v2_resp).await, status));
    }

    let current_user_resp = client
        .get(format!("{}/auth/user", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !current_user_resp.status().is_success() {
        return Ok(Value::Array(notifications));
    }

    let current_user = current_user_resp
        .json::<Value>()
        .await
        .map_err(|e| e.to_string())?;
    let Some(current_user_id) = current_user.get("id").and_then(Value::as_str) else {
        return Ok(Value::Array(notifications));
    };

    let self_invite_resp = client
        .get(format!("{}/auth/user/notifications", BASE_URL))
        .headers(build_headers(&token))
        .query(&[
            ("type", "invite"),
            ("sent", "true"),
            ("hidden", "false"),
            ("offset", "0"),
            ("n", "40"),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !self_invite_resp.status().is_success() {
        return Ok(Value::Array(notifications));
    }

    let self_invites = self_invite_resp
        .json::<Vec<Value>>()
        .await
        .map_err(|e| e.to_string())?;
    for notification in self_invites {
        let receiver_user_id = notification.get("receiverUserId").and_then(Value::as_str);
        if receiver_user_id == Some(current_user_id) {
            append_unique_notification(&mut notifications, notification);
        }
    }

    Ok(Value::Array(notifications))
}

#[tauri::command]
pub async fn delete_notification(
    state: State<'_, AuthState>,
    notification_id: String,
) -> Result<(), String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .delete(format!("{}/notifications/{}", BASE_URL, notification_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if resp.status().is_success() {
        return Ok(());
    }

    let v2_status = resp.status();
    let legacy_resp = client
        .put(format!(
            "{}/auth/user/notifications/{}/hide",
            BASE_URL, notification_id
        ))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !legacy_resp.status().is_success() {
        return Err(format!("{} (v2: {})", api_error(legacy_resp).await, v2_status));
    }

    Ok(())
}

#[tauri::command]
pub async fn clear_all_notifications(state: State<'_, AuthState>) -> Result<(), String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .delete(format!("{}/notifications", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let legacy_resp = client
        .put(format!("{}/auth/user/notifications/clear", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() && !legacy_resp.status().is_success() {
        return Err(format!(
            "{} (legacy: {})",
            api_error(resp).await,
            legacy_resp.status()
        ));
    }

    Ok(())
}

#[tauri::command]
pub async fn get_user(state: State<'_, AuthState>, user_id: String) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/users/{}", BASE_URL, user_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

/// `get_user` no longer returns `bio`, `badges` or avatar image urls; those now
/// live on `GET /profile/{userId}`.
#[tauri::command]
pub async fn get_public_profile(
    state: State<'_, AuthState>,
    user_id: String,
    as_self: Option<bool>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/profile/{}", BASE_URL, user_id))
        .headers(build_headers(&token))
        .query(&[("asSelf", if as_self.unwrap_or(false) { "true" } else { "false" })])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_mutual_friends(
    state: State<'_, AuthState>,
    user_id: String,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/users/{}/mutuals/friends", BASE_URL, user_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_group(state: State<'_, AuthState>, group_id: String) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/groups/{}", BASE_URL, group_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_friends(state: State<'_, AuthState>, offline: bool) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let mut all_friends: Vec<Value> = Vec::new();
    let page_size = 100;
    let mut offset = 0;

    loop {
        let resp = client
            .get(format!("{}/auth/user/friends", BASE_URL))
            .headers(build_headers(&token))
            .query(&[
                ("offline", if offline { "true" } else { "false" }),
                ("n", &page_size.to_string()),
                ("offset", &offset.to_string()),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }

        let page: Vec<Value> = resp.json().await.map_err(|e| e.to_string())?;
        let count = page.len();
        all_friends.extend(page);

        if count < page_size {
            break;
        }
        offset += page_size;
    }

    Ok(Value::Array(all_friends))
}

#[tauri::command]
pub async fn get_instance(
    state: State<'_, AuthState>,
    instance_id: String,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/instances/{}", BASE_URL, instance_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_world(state: State<'_, AuthState>, world_id: String) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/worlds/{}", BASE_URL, world_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_worlds(
    state: State<'_, AuthState>,
    query: String,
    tags: Vec<String>,
    offset: u32,
    n: u32,
    sort_field: Option<String>,
    order: Option<String>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let sort = sort_field.unwrap_or_else(|| "popularity".to_string());
    let order_val = order.unwrap_or_else(|| "descending".to_string());

    let client = reqwest::Client::new();
    let mut params: Vec<(&str, String)> = vec![
        ("n", n.to_string()),
        ("offset", offset.to_string()),
        ("sort", sort),
        ("order", order_val),
        ("releaseStatus", "public".to_string()),
    ];
    if !query.is_empty() {
        params.push(("search", query));
    }
    for tag in &tags {
        params.push(("tag", tag.clone()));
    }

    let resp = client
        .get(format!("{}/worlds", BASE_URL))
        .headers(build_headers(&token))
        .query(&params)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_recent_instances(state: State<'_, AuthState>) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/instances/recent", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn invite_myself_to_instance(
    state: State<'_, AuthState>,
    location: String,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/invite/myself/to/{}", BASE_URL, location))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_favorite_groups(state: State<'_, AuthState>) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/favorite/groups", BASE_URL))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_favorites(
    state: State<'_, AuthState>,
    r#type: Option<String>,
    tag: Option<String>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let page_size = 100;
    let mut offset = 0;
    let mut all_favorites: Vec<Value> = Vec::new();

    loop {
        let mut params: Vec<(&str, String)> =
            vec![("n", page_size.to_string()), ("offset", offset.to_string())];
        if let Some(ref val) = r#type {
            params.push(("type", val.clone()));
        }
        if let Some(ref val) = tag {
            params.push(("tag", val.clone()));
        }

        let resp = client
            .get(format!("{}/favorites", BASE_URL))
            .headers(build_headers(&token))
            .query(&params)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }

        let page: Vec<Value> = resp.json().await.map_err(|e| e.to_string())?;
        let count = page.len();
        all_favorites.extend(page);

        if count < page_size {
            break;
        }
        offset += page_size;
    }

    Ok(Value::Array(all_favorites))
}

#[tauri::command]
pub async fn add_favorite(
    state: State<'_, AuthState>,
    favorite_id: String,
    r#type: String,
    tags: Vec<String>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let payload = json!({ "favoriteId": favorite_id, "type": r#type, "tags": tags });
    let resp = client
        .post(format!("{}/favorites", BASE_URL))
        .headers(build_headers(&token))
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_favorite(
    state: State<'_, AuthState>,
    favorite_id: String,
) -> Result<(), String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .delete(format!("{}/favorites/{}", BASE_URL, favorite_id))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    Ok(())
}

#[tauri::command]
pub async fn invite_user(
    state: State<'_, AuthState>,
    user_id: String,
    instance_id: String,
    message_slot: Option<u32>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let payload = json!({
        "instanceId": instance_id,
        "messageSlot": message_slot.unwrap_or(0),
    });

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/invite/{}", BASE_URL, user_id))
        .headers(build_headers(&token))
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_my_avatars(state: State<'_, AuthState>, user_id: String) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let mut all_avatars: Vec<Value> = Vec::new();
    let page_size = 100;
    let mut offset = 0;

    loop {
        let resp = client
            .get(format!("{}/avatars", BASE_URL))
            .headers(build_headers(&token))
            .query(&[
                ("user", "me"),
                ("releaseStatus", "all"),
                ("n", &page_size.to_string()),
                ("offset", &offset.to_string()),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }

        let page: Vec<Value> = resp.json().await.map_err(|e| e.to_string())?;
        let count = page.len();
        all_avatars.extend(page);

        if count < page_size {
            break;
        }
        offset += page_size;
    }

    Ok(Value::Array(all_avatars))
}

#[tauri::command]
pub async fn get_my_worlds(state: State<'_, AuthState>) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let mut all_worlds: Vec<Value> = Vec::new();
    let page_size = 100;
    let mut offset = 0;

    loop {
        let resp = client
            .get(format!("{}/worlds", BASE_URL))
            .headers(build_headers(&token))
            .query(&[
                ("user", "me"),
                ("releaseStatus", "all"),
                ("sort", "updated"),
                ("order", "descending"),
                ("n", &page_size.to_string()),
                ("offset", &offset.to_string()),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }

        let page: Vec<Value> = resp.json().await.map_err(|e| e.to_string())?;
        let count = page.len();
        all_worlds.extend(page);

        if count < page_size {
            break;
        }
        offset += page_size;
    }

    Ok(Value::Array(all_worlds))
}

#[tauri::command]
pub async fn get_file_analysis(
    state: State<'_, AuthState>,
    file_id: String,
    version_number: u32,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{}/analysis/{}/{}",
            BASE_URL, file_id, version_number
        ))
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = resp.status();
    if status != StatusCode::OK {
        let body = resp.text().await.unwrap_or_default();

        if status == StatusCode::ACCEPTED {
            return Err("Analysis not yet available".to_string());
        }

        return Err(format!("API error: {}", status_detail(status, &body)));
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_inventory(
    state: State<'_, AuthState>,
    types: Option<String>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::new();
    let mut all_items: Vec<Value> = Vec::new();
    let page_size = 100;
    let mut offset = 0;
    let types_param = types
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    loop {
        let mut params: Vec<(&str, String)> = vec![
            ("n", page_size.to_string()),
            ("offset", offset.to_string()),
        ];
        if let Some(ref types) = types_param {
            params.push(("types", types.clone()));
        }

        let resp = client
            .get(format!("{}/inventory", BASE_URL))
            .headers(build_headers(&token))
            .query(&params)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }

        // The endpoint wraps items in {"data": [...], "totalCount": N};
        // tolerate a bare array too.
        let body: Value = resp.json().await.map_err(|e| e.to_string())?;
        let (page, total_count) = if let Some(array) = body.as_array() {
            (array.to_vec(), None)
        } else {
            let page = body
                .get("data")
                .and_then(Value::as_array)
                .map(|array| array.to_vec())
                .unwrap_or_default();
            let total = body
                .get("totalCount")
                .and_then(Value::as_u64)
                .map(|value| value as usize);
            (page, total)
        };
        let count = page.len();
        all_items.extend(page);

        if count < page_size {
            break;
        }
        if total_count.is_some_and(|total| all_items.len() >= total) {
            break;
        }
        offset += page_size;
    }

    Ok(Value::Array(all_items))
}

#[tauri::command]
pub async fn send_boop(
    state: State<'_, AuthState>,
    user_id: String,
    emoji_id: Option<String>,
    emoji_version: Option<u32>,
    inventory_item_id: Option<String>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    // BoopRequest is either inventoryItemId alone, or emojiId with optional version.
    let mut payload = json!({});
    if let Some(item_id) = inventory_item_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        payload["inventoryItemId"] = json!(item_id);
    } else {
        if let Some(emoji) = emoji_id
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            payload["emojiId"] = json!(emoji);
        }
        if let Some(version) = emoji_version {
            payload["emojiVersion"] = json!(version);
        }
    }

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/users/{}/boop", BASE_URL, user_id))
        .headers(build_headers(&token))
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_instance(
    state: State<'_, AuthState>,
    world_id: String,
    instance_type: String,
    region: String,
    owner_id: Option<String>,
    can_request_invite: Option<bool>,
) -> Result<Value, String> {
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let mut payload = json!({
        "worldId": world_id,
        "type": instance_type,
        "region": region,
        "canRequestInvite": can_request_invite.unwrap_or(false),
    });

    if let Some(owner) = owner_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
    {
        payload["ownerId"] = json!(owner);
    }

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/instances", BASE_URL))
        .headers(build_headers(&token))
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

/// Resolves an authenticated VRChat asset URL to the pre-signed CDN URL it redirects to,
/// which can be opened in a browser without credentials.
#[tauri::command]
pub async fn resolve_asset_url(
    state: State<'_, AuthState>,
    url: String,
) -> Result<String, String> {
    if !url.starts_with("https://api.vrchat.cloud/") {
        return Err("Unsupported asset URL".to_string());
    }
    let token = {
        let auth = state.0.lock().map_err(|e| e.to_string())?;
        auth.clone()
            .ok_or_else(|| "Not authenticated".to_string())?
    };

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .headers(build_headers(&token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = resp.status();
    if status.is_redirection() {
        if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
            return loc.to_str().map(|s| s.to_string()).map_err(|e| e.to_string());
        }
    }
    let body = resp.text().await.unwrap_or_default();
    Err(format!("API error: {}", status_detail(status, &body)))
}
