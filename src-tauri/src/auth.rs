use crate::store::{new_id, now, Account};
use serde::Deserialize;
use serde_json::{json, Value};

pub const MSA_CLIENT_ID: &str = "00000000402b5328";
// The legacy Minecraft launcher client id is a Microsoft-account application, so it
// only works against the Live Connect endpoints (the AAD v2 endpoint rejects it with
// AADSTS700016).
const DEVICE_CODE_URL: &str = "https://login.live.com/oauth20_connect.srf";
const TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStart {
    pub user_code: String,
    pub verification_uri: String,
    pub device_code: String,
    pub interval: u64,
    pub expires_in: u64,
    pub message: String,
}

#[derive(Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    #[serde(default)]
    interval: u64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

/// Reads a Microsoft response as text first so a rejected request reports the actual
/// reason instead of a JSON decode error.
async fn microsoft_json(
    res: reqwest::Response,
    what: &str,
) -> Result<Value, String> {
    let status = res.status();
    let text = res
        .text()
        .await
        .map_err(|e| format!("{what}: cannot read Microsoft response: {e}"))?;
    let value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    if let Some(desc) = value.get("error_description").and_then(|v| v.as_str()) {
        if !desc.is_empty() && (!status.is_success() || value.get("access_token").is_none()) {
            let code = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("error");
            return Err(format!("{what}: {} ({code})", friendly_ms_error(desc)));
        }
    }
    Ok(value)
}

fn friendly_ms_error(description: &str) -> String {
    let text = description.split("Trace ID").next().unwrap_or(description).trim();
    if description.contains("AADSTS700016") {
        return "Microsoft rejected this application id. Use a real client id.".into();
    }
    if description.contains("AADSTS7000218") || description.contains("AADSTS9002326") {
        return "Microsoft requires this app to be registered as a public client.".into();
    }
    text.to_string()
}

pub async fn device_start(http: &reqwest::Client) -> Result<DeviceStart, String> {
    let res = http
        .post(DEVICE_CODE_URL)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("scope", SCOPE),
            ("response_type", "device_code"),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft login could not start: {e}"))?;
    let value = microsoft_json(res, "Microsoft login").await?;
    let device_code = value
        .get("device_code")
        .and_then(|v| v.as_str())
        .ok_or("Microsoft login did not return a device code")?
        .to_string();
    let user_code = value
        .get("user_code")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let verification_uri = value
        .get("verification_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("https://www.microsoft.com/link")
        .to_string();
    let interval = value
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5);
    let expires_in = value
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(900);
    let message = value
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("Sign in with the code shown")
        .to_string();
    Ok(DeviceStart {
        user_code,
        verification_uri,
        device_code,
        interval: interval.max(5),
        expires_in,
        message,
    })
}

pub enum PollResult {
    Pending,
    Ready(Account),
}

#[derive(Deserialize, Debug)]
struct XblResponse {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: XblClaims,
}

#[derive(Deserialize, Debug)]
struct XblClaims {
    xui: Vec<Xui>,
}

#[derive(Deserialize, Debug)]
struct Xui {
    uhs: String,
}

#[derive(Deserialize)]
struct McLoginResponse {
    access_token: String,
    #[serde(default)]
    expires_in: u64,
}

#[derive(Deserialize)]
struct McProfile {
    id: String,
    name: String,
    #[serde(default)]
    skins: Vec<McSkin>,
}

#[derive(Deserialize)]
struct McSkin {
    url: String,
}

pub async fn device_poll(http: &reqwest::Client, device_code: &str) -> Result<PollResult, String> {
    let res = http
        .post(TOKEN_URL)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("scope", SCOPE),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft login poll failed: {e}"))?;
    let status = res.status();
    let text = res
        .text()
        .await
        .map_err(|e| format!("Microsoft login poll failed: {e}"))?;
    let value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));

    if let Some(error) = value.get("error").and_then(|v| v.as_str()) {
        let description = value
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        return match error {
            "authorization_pending" => Ok(PollResult::Pending),
            "slow_down" => Ok(PollResult::Pending),
            "expired_token" => Err("The login code expired, try again".into()),
            "authorization_declined" | "access_denied" => Err("Login was declined".into()),
            "invalid_grant" if description.contains("expired") => {
                Err("The login code expired, try again".into())
            }
            _ => Err(format!(
                "Microsoft login failed: {}",
                friendly_ms_error(description)
            )),
        };
    }
    if !status.is_success() {
        return Err(format!("Microsoft login failed (HTTP {status})"));
    }
    let access = value
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("Microsoft login returned no token")?
        .to_string();
    let refresh_token = value
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expires_in = value.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(0);
    let account = exchange_msa(http, &access, refresh_token, expires_in).await?;
    Ok(PollResult::Ready(account))
}

async fn exchange_msa(
    http: &reqwest::Client,
    msa_token: &str,
    refresh_token: Option<String>,
    expires_in: u64,
) -> Result<Account, String> {
    // 1. Xbox Live user token
    let xbl: XblResponse = http
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={msa_token}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| format!("Xbox Live auth failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Xbox Live rejected the Microsoft token: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Xbox Live auth response invalid: {e}"))?;

    // 2. XSTS token for Minecraft
    let xsts_res = http
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl.token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| format!("XSTS auth failed: {e}"))?;

    let xsts_status = xsts_res.status();
    let xsts_body: Value = xsts_res
        .json()
        .await
        .map_err(|e| format!("XSTS response invalid: {e}"))?;
    if !xsts_status.is_success() {
        let xerr = xsts_body.get("XErr").and_then(|v| v.as_u64()).unwrap_or(0);
        let msg = match xerr {
            2148916233 => "This Microsoft account has no Xbox profile. Create one at xbox.com first.",
            2148916235 => "Xbox Live is not available in this account's country.",
            2148916236 | 2148916237 => "This account needs adult verification.",
            2148916238 => "This is a child account and must be added to a Microsoft family first.",
            2148916227 => "This account has been banned from Xbox Live.",
            _ => "Xbox Live refused the login.",
        };
        return Err(msg.to_string());
    }
    let xsts_token = xsts_body
        .get("Token")
        .and_then(|v| v.as_str())
        .ok_or("XSTS returned no token")?
        .to_string();
    let uhs = xsts_body
        .get("DisplayClaims")
        .and_then(|v| v.get("xui"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.get("uhs"))
        .and_then(|v| v.as_str())
        .ok_or("XSTS returned no user hash")?
        .to_string();

    // 3. Minecraft services token
    let login: McLoginResponse = http
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{xsts_token}") }))
        .send()
        .await
        .map_err(|e| format!("Minecraft login failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Minecraft login rejected: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Minecraft login response invalid: {e}"))?;

    // 4. profile (also tells us whether the account owns the game)
    let profile_res = http
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&login.access_token)
        .send()
        .await
        .map_err(|e| format!("Minecraft profile request failed: {e}"))?;
    if profile_res.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("This account does not own Minecraft: Java Edition.".into());
    }
    let profile: McProfile = profile_res
        .error_for_status()
        .map_err(|e| format!("Minecraft profile error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Minecraft profile invalid: {e}"))?;

    let expires = login.expires_in as i64 * 1000;
    Ok(Account {
        id: profile.id.clone(),
        name: profile.name,
        uuid: profile.id,
        kind: "msa".into(),
        access_token: Some(login.access_token),
        refresh_token,
        expires_at: Some(now() + expires),
        skin_url: profile.skins.first().map(|s| s.url.clone()),
        xuid: Some(uhs),
    })
}

/// Refreshes an expired Microsoft session using its refresh token.
pub async fn refresh(http: &reqwest::Client, account: &Account) -> Result<Account, String> {
    let refresh_token = account
        .refresh_token
        .clone()
        .ok_or("Session expired, sign in again")?;
    let res = http
        .post(TOKEN_URL)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("scope", SCOPE),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("Token refresh failed: {e}"))?;
    let value = microsoft_json(res, "Token refresh").await?;
    let access = value
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Session expired, sign in again".to_string())?
        .to_string();
    let next_refresh = value
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or(Some(refresh_token));
    let expires_in = value.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(0);
    let mut updated = exchange_msa(http, &access, next_refresh, expires_in).await?;
    updated.id = account.id.clone();
    updated.name = if updated.name.is_empty() {
        account.name.clone()
    } else {
        updated.name
    };
    Ok(updated)
}

pub async fn ensure_fresh(
    http: &reqwest::Client,
    account: &Account,
) -> Result<Account, String> {
    if account.kind != "msa" {
        return Ok(account.clone());
    }
    let expired = account
        .expires_at
        .map(|e| e < now() + 120_000)
        .unwrap_or(true);
    if !expired {
        return Ok(account.clone());
    }
    refresh(http, account).await
}

/// Deterministic offline UUID, same scheme vanilla servers use.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes = hasher.finalize();
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn offline_account(name: &str) -> Account {
    Account {
        id: new_id(),
        name: name.to_string(),
        uuid: offline_uuid(name),
        kind: "offline".into(),
        access_token: None,
        refresh_token: None,
        expires_at: None,
        skin_url: None,
        xuid: None,
    }
}
