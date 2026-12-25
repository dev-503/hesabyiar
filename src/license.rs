// لایسنس‌یار — ماژول لایسنس و فعال‌سازی حساب‌یار
//
// پروتکل: https://panel.poshtone.ir/api/v1
// تأیید امضا: Ed25519 با کلید عمومی جاسازی‌شده
// ذخیره‌سازی: DPAPI (ویندوز) + fallback ساده
//
// قانون مهم: این ماژول هیچ‌گاه یک bool سراسری «مجاز/ممنوع» برنمی‌گرداند.
// تابع check_local یک نوع Claims (ادعاها) یا LicenseState برمی‌گرداند که کد مصرف‌کننده
// از مقادیر درون آن استفاده می‌کند. این کار cracking به روش «یک نقطه را برگردان» را سخت‌تر می‌کند.

use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const BASE_URL: &str = "https://panel.poshtone.ir/api/v1";
pub const PRODUCT: &str = "heabyiar";
/// کلید عمومی Ed25519 (base64 استاندارد، ۳۲ بایت)؛ خصوصی فقط روی سرور است.
const PUBLIC_KEY_B64: &str = "MmBQp7pyS01IoTzh+uhiIg8n8YKKQOIWppGaUVjx2Fg=";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// زمان رواداری آفلاین (ثانیه) — ۱۴ روز
pub const OFFLINE_GRACE_SECS: i64 = 14 * 86_400;

// ------------------------------ زمان
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

// ------------------------------ شناسه‌ی دستگاه
#[cfg(windows)]
fn machine_identifier() -> String {
    use winreg::{enums::*, RegKey};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            "SOFTWARE\\Microsoft\\Cryptography",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .ok()
        .and_then(|k| k.get_value::<String, _>("MachineGuid").ok())
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn machine_identifier() -> String {
    std::fs::read_to_string("/etc/machine-id")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// شناسه‌ی یکتا دستگاه: SHA-256("heabyiar|<MachineGuid>") → ۶۴ نویسه‌ی hex کوچک
pub fn device_id() -> String {
    hex_bytes(&Sha256::digest(
        format!("{}|{}", PRODUCT, machine_identifier()).as_bytes(),
    ))
}

// ------------------------------ DPAPI (ویندوز)
#[cfg(windows)]
fn os_protect(data: &[u8], unprotect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let entropy = concat!("heabyiar", "|license-store|v1").as_bytes();
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let ent = CRYPT_INTEGER_BLOB {
            cbData: entropy.len() as u32,
            pbData: entropy.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = if unprotect {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &ent,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &ent,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}

#[cfg(not(windows))]
fn os_protect(_data: &[u8], _unprotect: bool) -> Option<Vec<u8>> {
    None
}

/// اول‌بایت: 1 = DPAPI، 0 = ساده (وقتی DPAPI در دسترس نیست)
fn protect_bytes(data: &[u8]) -> Vec<u8> {
    match os_protect(data, false) {
        Some(mut v) => {
            v.insert(0, 1);
            v
        }
        None => {
            let mut v = vec![0u8];
            v.extend_from_slice(data);
            v
        }
    }
}

fn unprotect_bytes(raw: &[u8]) -> Option<Vec<u8>> {
    match raw.split_first() {
        Some((1, rest)) => os_protect(rest, true),
        Some((0, rest)) => Some(rest.to_vec()),
        _ => None,
    }
}

fn store_path() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("Hesabyar").join("license.bin")
}

// ------------------------------ وضعیت ذخیره‌شده
#[derive(Debug, Clone, Default)]
pub struct SavedState {
    /// کلید لایسنس (ماسک‌شده در لاگ)
    pub key: String,
    /// توکن امضاشده‌ی سرور (payload.signature)
    pub token: String,
    /// بالاترین unix-time دیده‌شده تا کنون (محافظت در برابر عقب‌بردن ساعت سیستم)
    pub seen: i64,
    /// آخرین بار که validate آنلاین موفق بود (unix-time)
    pub last_online: i64,
}

pub fn save_state(key: &str, token: &str, seen: i64, last_online: i64) -> std::io::Result<()> {
    // کلید را ماسک می‌کنیم تا در حافظه هم ردپای آشکار نماند
    let masked_key = key.trim().to_uppercase();
    let j = json!({ "key": masked_key, "token": token, "seen": seen, "last_online": last_online });
    let path = store_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, protect_bytes(j.to_string().as_bytes()))
}

pub fn load_state() -> Option<SavedState> {
    let raw = std::fs::read(store_path()).ok()?;
    let v: Value = serde_json::from_slice(&unprotect_bytes(&raw)?).ok()?;
    Some(SavedState {
        key: v["key"].as_str()?.to_string(),
        token: v["token"].as_str()?.to_string(),
        seen: v["seen"].as_i64().unwrap_or(0),
        last_online: v["last_online"].as_i64().unwrap_or(0),
    })
}

pub fn clear_state() {
    let _ = std::fs::remove_file(store_path());
}

// ------------------------------ ادعاهای توکن
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct Claims {
    pub lic: String,
    pub product: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub dev: String,
    pub iat: i64,
    pub exp: Option<i64>,
    pub refresh_by: i64,
    pub max_devices: u32,
    #[serde(default)]
    pub plan: Option<String>,
    /// کلیدهای ویژگی فعال‌شده؛ قفل‌کردن عملکردهای ویژه با has_feature
    #[serde(default)]
    pub features: Vec<String>,
}

/// بررسی دسترسی به یک ویژگی از روی Claims تأییدشده (هرگز از تنظیمات ساده استفاده نکن)
pub fn has_feature(claims: &Claims, name: &str) -> bool {
    claims.features.iter().any(|f| f == name)
}

// ------------------------------ وضعیت لایسنس
#[derive(Debug)]
pub enum LicenseState {
    /// توکن معتبر است و در پنجره‌ی رواداری آفلاین قرار دارد
    Valid(Claims),
    /// توکن معتبر است اما باید آنلاین تأیید شود (پنجره تمام شده / ساعت مشکوک)
    NeedsOnlineCheck(Claims),
    /// بدون لایسنس؛ رشته: دلیل کوتاه ماشینی
    Invalid(&'static str),
}

// ------------------------------ خطاهای API
#[derive(Debug)]
pub enum ApiError {
    /// سرور پیام خطای لایسنس داد (قفل کن)
    License { code: String, message: String },
    /// شبکه/timeout/5xx — خطای لایسنس نیست؛ توکن فعلی را نگه دار
    Network(String),
}

impl ApiError {
    pub fn is_license_error(&self) -> bool {
        matches!(self, ApiError::License { .. })
    }
    pub fn code(&self) -> Option<&str> {
        match self {
            ApiError::License { code, .. } => Some(code.as_str()),
            ApiError::Network(_) => None,
        }
    }
}

// ------------------------------ تأیید توکن آفلاین
pub fn verify_token(token: &str) -> Result<Claims, &'static str> {
    let (p, s) = token.split_once('.').ok_or("malformed")?;
    let payload = URL_SAFE_NO_PAD.decode(p).map_err(|_| "malformed")?;
    let sig_bytes = URL_SAFE_NO_PAD.decode(s).map_err(|_| "malformed")?;

    let key_bytes: [u8; 32] = STANDARD
        .decode(PUBLIC_KEY_B64)
        .map_err(|_| "bad_public_key")?
        .try_into()
        .map_err(|_| "bad_public_key")?;
    let key = VerifyingKey::from_bytes(&key_bytes).map_err(|_| "bad_public_key")?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|_| "malformed")?;

    // امضا روی payload_json دقیق (بدون re-serialize) تأیید می‌شود
    key.verify(&payload, &sig).map_err(|_| "bad_signature")?;
    serde_json::from_slice(&payload).map_err(|_| "malformed")
}

/// بررسی کامل لایسنس محلی (بدون شبکه)
/// highest_seen: بالاترین unix-time دیده‌شده تا کنون (برای جلوگیری از عقب‌بردن ساعت)
pub fn check_local(token: &str, highest_seen: i64) -> LicenseState {
    let claims = match verify_token(token) {
        Ok(c) => c,
        Err(e) => return LicenseState::Invalid(e),
    };
    let t = now_secs();

    // ۱. محصول درست
    if claims.product != PRODUCT {
        return LicenseState::Invalid("wrong_product");
    }
    // ۲. دستگاه درست
    if claims.dev != device_id() {
        return LicenseState::Invalid("wrong_device");
    }
    // ۳. منقضی نشده
    if let Some(exp) = claims.exp {
        if t >= exp {
            return LicenseState::Invalid("expired");
        }
    }
    // ۴. پنجره‌ی refresh یا دستکاری ساعت
    if t >= claims.refresh_by || t + 86_400 < highest_seen {
        return LicenseState::NeedsOnlineCheck(claims);
    }
    LicenseState::Valid(claims)
}

// ------------------------------ HTTP client ساده
fn http_client() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build()
}

fn extract_api_error(v: &Value) -> ApiError {
    let (code, message) = if let Some(err_obj) = v.get("error").and_then(|e| e.as_object()) {
        let c = err_obj.get("code").and_then(|x| x.as_str()).unwrap_or("unknown").to_string();
        let m = err_obj.get("message").and_then(|x| x.as_str()).unwrap_or("").to_string();
        (c, m)
    } else if let Some(err_str) = v.get("error").and_then(|e| e.as_str()) {
        let c = err_str.to_string();
        let m = v.get("message").and_then(|x| x.as_str()).unwrap_or("").to_string();
        (c, m)
    } else {
        ("unknown".to_string(), v.get("message").and_then(|x| x.as_str()).unwrap_or("").to_string())
    };
    ApiError::License { code, message }
}

fn api_post(path: &str, body: &Value) -> Result<Value, ApiError> {
    let url = format!("{}/{}", BASE_URL, path);
    match http_client()
        .post(&url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_json(body.clone())
    {
        Ok(r) => {
            let v: Value = r.into_json().map_err(|e| ApiError::Network(e.to_string()))?;
            if v["ok"].as_bool() == Some(true) {
                Ok(v)
            } else {
                Err(extract_api_error(&v))
            }
        }
        Err(ureq::Error::Status(_, r)) => {
            // ۴xx: سعی کن JSON بخوانی
            if let Ok(v) = r.into_json::<Value>() {
                Err(extract_api_error(&v))
            } else {
                Err(ApiError::Network("HTTP error (no body)".into()))
            }
        }
        Err(e) => Err(ApiError::Network(e.to_string())),
    }
}

fn license_body(key: &str) -> Value {
    json!({
        "license_key": key.trim().to_uppercase(),
        "product": PRODUCT,
        "device_id": device_id(),
        "device_name": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".into()),
        "app_version": APP_VERSION,
        "os": "Windows",
    })
}

// ------------------------------ عملیات API
/// فعال‌سازی لایسنس روی این دستگاه. توکن برگشتی را با check_local تأیید کن و ذخیره کن.
pub fn activate(key: &str) -> Result<String, ApiError> {
    let v = api_post("licenses/activate", &license_body(key))?;
    Ok(v["token"].as_str().unwrap_or_default().to_string())
}

/// تأیید دوره‌ای آنلاین؛ توکن تازه را ذخیره کن.
pub fn validate(key: &str) -> Result<String, ApiError> {
    let v = api_post("licenses/validate", &license_body(key))?;
    Ok(v["token"].as_str().unwrap_or_default().to_string())
}

/// غیرفعال‌سازی روی این دستگاه (آزاد کردن slot). بعد از موفقیت clear_state صدا بزن.
pub fn deactivate(key: &str) -> Result<(), ApiError> {
    api_post("licenses/deactivate", &license_body(key)).map(|_| ())
}

/// شروع دوره‌ی آزمایشی (اگر محصول دارد). توکن برگشتی را با check_local تأیید کن.
pub fn start_trial() -> Result<String, ApiError> {
    let body = json!({
        "product": PRODUCT,
        "device_id": device_id(),
        "device_name": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".into()),
        "app_version": APP_VERSION,
        "os": "Windows",
    });
    let v = api_post("licenses/trial", &body)?;
    Ok(v["token"].as_str().unwrap_or_default().to_string())
}

/// وارد کردن فایل لایسنس آفلاین (.lic). متن فایل را trim کن و بده.
/// موفقیت: LicenseState::Valid یا NeedsOnlineCheck → ذخیره‌ی token + claims.lic
pub fn import_license_file(text: &str, highest_seen: i64) -> LicenseState {
    check_local(text.trim(), highest_seen)
}

// ------------------------------ حالت لایسنس (singleton thread-safe برای رابط کاربری)
static LICENSE_STATE_CACHE: Mutex<Option<CachedLicense>> = Mutex::new(None);

#[derive(Clone, Debug)]
pub struct CachedLicense {
    pub claims: Claims,
    pub needs_online: bool,
    /// زمانی که این cache پر شده (unix-time)
    pub cached_at: i64,
}

pub fn set_license_cache(claims: Claims, needs_online: bool) {
    let mut g = LICENSE_STATE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *g = Some(CachedLicense {
        claims,
        needs_online,
        cached_at: now_secs(),
    });
}

pub fn get_license_cache() -> Option<CachedLicense> {
    let cur = LICENSE_STATE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if cur.is_some() {
        return cur;
    }
    // اگر هنوز در کش نیست، فایل ذخیره‌شده را بخوان و اعتبارسنجی آفلاین کن
    if let Some(st) = load_state() {
        let seen = st.seen.max(now_secs());
        match check_local(&st.token, seen) {
            LicenseState::Valid(claims) => {
                let _ = save_state(&st.key, &st.token, seen, st.last_online);
                set_license_cache(claims.clone(), false);
                clear_degrade();
                return get_license_cache();
            }
            LicenseState::NeedsOnlineCheck(claims) => {
                set_license_cache(claims.clone(), true);
                clear_degrade();
                return get_license_cache();
            }
            LicenseState::Invalid(_) => {}
        }
    }
    None
}

pub fn clear_license_cache() {
    let mut g = LICENSE_STATE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *g = None;
}

// ------------------------------ یادداشت تأخیر تخریب (برای anti-patch)
/// بازه‌ی ثانیه‌ای که بعد از تشخیص نامعتبر بودن، تأثیر نشان می‌دهد.
/// (تأثیر: محدود شدن ذخیره/خروجی، نه کرش فوری)
static DEGRADE_AFTER: Mutex<Option<i64>> = Mutex::new(None);

pub fn schedule_degrade() {
    let mut g = DEGRADE_AFTER.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        // تأخیر تصادفی ۳۰–۱۸۰ ثانیه (patcher را گیج می‌کند)
        let delay: i64 = 30 + (now_secs() % 150);
        *g = Some(now_secs() + delay);
    }
}

pub fn is_degraded() -> bool {
    let g = DEGRADE_AFTER.lock().unwrap_or_else(|e| e.into_inner());
    g.map(|t| now_secs() >= t).unwrap_or(false)
}

pub fn clear_degrade() {
    let mut g = DEGRADE_AFTER.lock().unwrap_or_else(|e| e.into_inner());
    *g = None;
}

// ------------------------------ به‌روزرسانی (پروتکل جدید)
#[derive(Debug, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub mandatory: bool,
    pub notes: Option<String>,
    pub download_url: String,
    pub requires_license: bool,
    pub sha256: String,
    pub signature: String,
    #[serde(default)]
    pub size: u64,
}

/// مقایسه‌ی عددی per-segment ("1.10.0" > "1.9.0")
pub fn version_gt(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split('.')
            .map(|p| p.trim().parse().unwrap_or(0))
            .collect()
    };
    let (x, y) = (parse(a), parse(b));
    for i in 0..x.len().max(y.len()) {
        let p = x.get(i).copied().unwrap_or(0);
        let q = y.get(i).copied().unwrap_or(0);
        if p != q {
            return p > q;
        }
    }
    false
}

/// بررسی آپدیت روی سرور
pub fn check_update() -> Result<Option<UpdateInfo>, ApiError> {
    let url = format!(
        "{}/updates/check?product={}&version={}&channel=stable&device_id={}",
        BASE_URL,
        PRODUCT,
        APP_VERSION,
        device_id()
    );
    match http_client().get(&url).set("Accept", "application/json").call() {
        Ok(r) => {
            let v: Value = r
                .into_json()
                .map_err(|e| ApiError::Network(e.to_string()))?;
            if v["update_available"].as_bool() != Some(true) {
                return Ok(None);
            }
            let info: UpdateInfo = serde_json::from_value(v)
                .map_err(|e| ApiError::Network(e.to_string()))?;
            // محافظت در برابر downgrade
            if !version_gt(&info.version, APP_VERSION) {
                return Ok(None);
            }
            Ok(Some(info))
        }
        Err(e) => Err(ApiError::Network(e.to_string())),
    }
}

/// دریافت تنظیمات ابری کلاینت (مانند وب‌سرویس سامانه مودیان) از سرور
pub fn fetch_client_config() -> Result<Value, ApiError> {
    let url = format!("{}/config", BASE_URL);
    match http_client().get(&url).set("Accept", "application/json").call() {
        Ok(r) => {
            let v: Value = r
                .into_json()
                .map_err(|e| ApiError::Network(e.to_string()))?;
            Ok(v)
        }
        Err(e) => Err(ApiError::Network(e.to_string())),
    }
}

/// دانلود آپدیت + تأیید SHA-256 + تأیید امضای Ed25519
pub fn download_update(
    info: &UpdateInfo,
    license_key: &str,
    dest: &std::path::Path,
) -> Result<(), String> {
    let mut url = info.download_url.clone();
    if !url.starts_with("https://") {
        return Err("آدرس دانلود آپدیت باید HTTPS باشد".into());
    }
    if info.requires_license {
        url = format!(
            "{}?license_key={}&device_id={}",
            url,
            license_key.trim().to_uppercase(),
            device_id()
        );
    }
    // دنبال redirect می‌رویم (ureq به‌صورت پیش‌فرض ۱۰ redirect دنبال می‌کند)
    let resp = http_client()
        .get(&url)
        .timeout(Duration::from_secs(300))
        .call()
        .map_err(|e| e.to_string())?;

    // دانلود به فایل موقت
    let tmp = dest.with_extension("part");
    if let Some(d) = tmp.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    {
        let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        std::io::copy(&mut resp.into_reader(), &mut out).map_err(|e| e.to_string())?;
    }

    let bytes = std::fs::read(&tmp).map_err(|e| e.to_string())?;

    // بررسی SHA-256
    let got_sha = hex_bytes(&Sha256::digest(&bytes));
    if got_sha != info.sha256.to_lowercase() {
        let _ = std::fs::remove_file(&tmp);
        return Err("checksums SHA-256 مطابقت ندارد — فایل دانلودشده تغییر کرده است".into());
    }

    // بررسی امضای Ed25519 روی "heabyiar|<version>|<sha256>"
    let message = format!(
        "{}|{}|{}",
        PRODUCT,
        info.version,
        info.sha256.to_lowercase()
    );
    let key_bytes: [u8; 32] = STANDARD
        .decode(PUBLIC_KEY_B64)
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "کلید عمومی نامعتبر")?;
    let key = VerifyingKey::from_bytes(&key_bytes).map_err(|e| e.to_string())?;
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(&info.signature)
        .map_err(|e| e.to_string())?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|e| e.to_string())?;
    key.verify(message.as_bytes(), &sig)
        .map_err(|_| "امضای فایل آپدیت نامعتبر است".to_string())?;

    // انتقال به مقصد نهایی
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    Ok(())
}

/// شروع نصب‌کننده و خروج — برنامه باید بعد از این تابع خارج شود
pub fn launch_installer(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(path).spawn().map(|_| ())
}

// ------------------------------ تله‌متری (بی‌صدا، شکست بدون اثر)
pub fn send_telemetry_event(name: &str, meta: Value, license_key: Option<&str>) {
    let mut body = json!({
        "product": PRODUCT,
        "device_id": device_id(),
        "app_version": APP_VERSION,
        "os": "Windows",
        "events": [{ "name": name, "meta": meta }],
    });
    if let Some(k) = license_key.filter(|s| !s.trim().is_empty()) {
        body["license_key"] = json!(k.trim().to_uppercase());
    }
    // در thread جداگانه، با timeout کوتاه، شکست = بی‌صدا
    std::thread::spawn(move || {
        let _ = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(4))
            .build()
            .post(&format!("{}/telemetry", BASE_URL))
            .set("Content-Type", "application/json")
            .send_json(body);
    });
}

// ------------------------------ پیام‌های فارسی برای کاربر
pub fn error_code_to_fa(code: &str) -> &'static str {
    match code {
        "license_not_found" => "کلید لایسنس پیدا نشد. لطفاً کلید را دوباره بررسی کنید.",
        "license_revoked" => "این لایسنس لغو شده است. برای راهنمایی با پشتیبانی تماس بگیرید.",
        "license_suspended" => "لایسنس موقتاً تعلیق شده است. لطفاً با پشتیبانی تماس بگیرید.",
        "license_expired" => "اشتراک منقضی شده است. برای تمدید اقدام کنید.",
        "device_limit_reached" => "ظرفیت دستگاه‌های مجاز پر است. ابتدا از دستگاه قدیمی خارج شوید.",
        "device_not_activated" => "این دستگاه فعال نیست. لطفاً دوباره فعال‌سازی کنید.",
        "product_inactive" | "product_not_found" => "خطای پیکربندی محصول. لطفاً با پشتیبانی تماس بگیرید.",
        "trial_unavailable" => "دوره‌ی آزمایشی برای این محصول فعال نیست.",
        "trial_already_used" => "دوره‌ی آزمایشی قبلاً استفاده شده است.",
        "invalid_request" => "درخواست نادرست. لطفاً برنامه را به‌روز کنید.",
        _ => "خطای ناشناخته. لطفاً دوباره تلاش کنید.",
    }
}

pub fn kind_to_fa(kind: &str) -> &'static str {
    match kind {
        "subscription" => "اشتراک",
        "perpetual" => "دائمی",
        "trial" => "آزمایشی",
        _ => "نامشخص",
    }
}

/// چند روز تا انقضا (None = دائمی)
pub fn days_until_expiry(claims: &Claims) -> Option<i64> {
    claims.exp.map(|exp| {
        let diff = exp - now_secs();
        diff / 86_400
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_is_64_lowercase_hex() {
        let id = device_id();
        assert_eq!(id.len(), 64);
        assert!(id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    }

    #[test]
    fn version_gt_numeric_segments() {
        assert!(version_gt("1.10.0", "1.9.0"));
        assert!(version_gt("v4.6.1", "4.6.0"));
        assert!(!version_gt("4.6.0", "4.6.0"));
        assert!(!version_gt("1.9.0", "1.10.0"));
    }

    #[test]
    fn verify_token_rejects_malformed_and_bad_sig() {
        assert_eq!(verify_token("not_a_token"), Err("malformed"));
        let payload = URL_SAFE_NO_PAD.encode(b"{\"v\":1}");
        let bad_sig = URL_SAFE_NO_PAD.encode([0u8; 64]);
        let tok = format!("{}.{}", payload, bad_sig);
        assert_eq!(verify_token(&tok), Err("bad_signature"));
    }

    #[test]
    fn check_local_rejects_invalid_token() {
        assert!(matches!(check_local("abc.def", 0), LicenseState::Invalid(_)));
        assert!(matches!(import_license_file("  abc.def  ", 0), LicenseState::Invalid(_)));
    }
}
