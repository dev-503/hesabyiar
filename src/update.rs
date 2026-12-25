// به‌روزرسانی حساب‌یار — پروتکل جدید (license-aware)
//
// * بررسی آپدیت یک بار در ۲۴ ساعت (زمان آخرین بررسی در فایل ذخیره می‌شود).
// * دانلود به پوشه‌ی موقت؛ تأیید SHA-256 + امضای Ed25519 قبل از نصب.
// * اگر requires_license=true باشد، license_key و device_id به URL اضافه می‌شود.
// * اگر mandatory=true باشد، رابط استفاده‌ی عادی را مسدود می‌کند.
// * شکست شبکه = بی‌صدا؛ هرگز برنامه را بلوک نمی‌کند.

use crate::license;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static STAGED: Mutex<Option<StagedUpdate>> = Mutex::new(None);

#[derive(Clone, Debug)]
pub struct StagedUpdate {
    pub path: PathBuf,
    pub info: StoredUpdateInfo,
}

/// اطلاعات آپدیت که باید بین restartها حفظ شوند
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct StoredUpdateInfo {
    pub version: String,
    pub mandatory: bool,
    pub notes: Option<String>,
    pub sha256: String,
}

fn update_meta_path(dir: &Path) -> PathBuf {
    dir.join("update").join("update-meta.json")
}

fn last_check_path(dir: &Path) -> PathBuf {
    dir.join("update").join("last-check.txt")
}

/// آیا از آخرین بررسی بیش از ۲۴ ساعت گذشته؟
pub fn should_check(dir: &Path) -> bool {
    let path = last_check_path(dir);
    match fs::read_to_string(&path) {
        Ok(s) => {
            let t: i64 = s.trim().parse().unwrap_or(0);
            license::now_secs() - t > 86_400
        }
        Err(_) => true,
    }
}

fn save_last_check(dir: &Path) {
    let path = last_check_path(dir);
    if let Some(d) = path.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(path, license::now_secs().to_string());
}

fn verify_sha256(path: &Path, expected_hex: &str) -> bool {
    use sha2::{Digest, Sha256};
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(_) => return false,
    };
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|x| format!("{:02x}", x))
        .collect();
    got == expected_hex.trim().to_ascii_lowercase()
}

/// بارگذاری آپدیت staged از جلسه‌ی قبل
pub fn load_staged(dir: &Path) {
    let meta_path = update_meta_path(dir);
    if let Ok(text) = fs::read_to_string(&meta_path) {
        if let Ok(info) = serde_json::from_str::<StoredUpdateInfo>(&text) {
            // جستجوی فایل exe در پوشه‌ی update
            let update_dir = dir.join("update");
            if let Ok(rd) = fs::read_dir(&update_dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().map(|x| x == "exe").unwrap_or(false) {
                        if verify_sha256(&p, &info.sha256) {
                            let mut g = STAGED.lock().unwrap_or_else(|e| e.into_inner());
                            *g = Some(StagedUpdate { path: p, info });
                        } else {
                            let _ = fs::remove_file(&p);
                        }
                        return;
                    }
                }
            }
        }
    }
}

/// آپدیت staged (برای نمایش در UI یا نصب پس از خروج)
pub fn get_staged() -> Option<StagedUpdate> {
    STAGED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn clear_staged(dir: &Path) {
    let mut g = STAGED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = g.take() {
        let _ = fs::remove_file(&s.path);
    }
    let _ = fs::remove_file(update_meta_path(dir));
}

/// بررسی آپدیت و دانلود آن در پس‌زمینه.
/// Returns: پیام لاگ کوتاه.
pub fn check_and_stage(dir: &Path, license_key: &str) -> String {
    if !should_check(dir) {
        return "به‌روزرسانی: هنوز ۲۴ ساعت نگذشته".into();
    }
    save_last_check(dir);

    let info = match license::check_update() {
        Ok(Some(i)) => i,
        Ok(None) => return "برنامه به‌روز است".into(),
        Err(e) => return format!("بررسی آپدیت ناموفق: {:?}", e),
    };

    let dest = dir
        .join("update")
        .join(format!("hesabyar-{}.exe", info.version));

    // اگر قبلاً دانلود شده باشد
    if dest.exists() {
        let mut g = STAGED.lock().unwrap_or_else(|e| e.into_inner());
        *g = Some(StagedUpdate {
            path: dest,
            info: StoredUpdateInfo {
                version: info.version.clone(),
                mandatory: info.mandatory,
                notes: info.notes.clone(),
                sha256: info.sha256.clone(),
            },
        });
        return format!("آپدیت نسخه {} آماده است (قبلاً دانلود شده)", info.version);
    }

    match license::download_update(&info, license_key, &dest) {
        Ok(()) => {
            // ذخیره‌ی meta برای جلسه‌ی بعد
            let meta = StoredUpdateInfo {
                version: info.version.clone(),
                mandatory: info.mandatory,
                notes: info.notes.clone(),
                sha256: info.sha256.clone(),
            };
            if let Ok(j) = serde_json::to_string(&meta) {
                let _ = fs::write(update_meta_path(dir), j);
            }
            let mut g = STAGED.lock().unwrap_or_else(|e| e.into_inner());
            *g = Some(StagedUpdate { path: dest, info: meta.clone() });
            format!("آپدیت نسخه {} دانلود و تأیید شد", meta.version)
        }
        Err(e) => {
            let _ = fs::remove_file(&dest);
            format!("دانلود آپدیت ناموفق: {}", e)
        }
    }
}

/// نصب آپدیت staged (در پایان برنامه)
pub fn apply_on_exit() -> Option<String> {
    let staged = {
        let mut g = STAGED.lock().unwrap_or_else(|e| e.into_inner());
        g.take()
    }?;

    if !staged.path.exists() {
        return Some("فایل آپدیت یافت نشد".into());
    }
    if !verify_sha256(&staged.path, &staged.info.sha256) {
        let _ = fs::remove_file(&staged.path);
        return Some("فایل آپدیت دستکاری شده و اجرا نشد".into());
    }

    let target = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return Some(format!("مسیر برنامه مشخص نشد: {}", e)),
    };

    let helper = staged.path.with_file_name("apply-update.cmd");
    if let Err(e) = write_helper(&helper, &staged.path, &target) {
        return Some(format!("ساخت اسکریپت آپدیت ناموفق: {}", e));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match std::process::Command::new("cmd")
            .args(["/C", &helper.to_string_lossy().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(_) => Some(format!(
                "آپدیت نسخه {} برنامه‌ریزی شد",
                staged.info.version
            )),
            Err(e) => Some(format!("اجرای اسکریپت آپدیت ناموفق: {}", e)),
        }
    }
    #[cfg(not(windows))]
    {
        Some("آپدیت فقط روی ویندوز پشتیبانی می‌شود".into())
    }
}

fn write_helper(
    path: &Path,
    new_exe: &Path,
    target: &Path,
) -> Result<(), String> {
    let esc = |p: &Path| {
        p.to_string_lossy()
            .replace('"', "")
            .replace('%', "%%")
            .replace('&', "")
            .replace('^', "")
            .replace('|', "")
    };
    let body = format!(
        "@echo off\r\n\
         setlocal enableextensions\r\n\
         set \"NEW={new}\"\r\n\
         set \"TGT={tgt}\"\r\n\
         for /l %%i in (1,1,120) do (\r\n\
         \x20 copy /y \"%NEW%\" \"%TGT%\" >nul 2>nul && goto ok\r\n\
         \x20 ping -n 2 127.0.0.1 >nul\r\n\
         )\r\n\
         goto end\r\n\
         :ok\r\n\
         del /f /q \"%NEW%\" >nul 2>nul\r\n\
         start \"\" \"%TGT%\"\r\n\
         :end\r\n\
         del /f /q \"%~f0\" >nul 2>nul\r\n",
        new = esc(new_exe),
        tgt = esc(target)
    );
    fs::write(path, body.as_bytes()).map_err(|e| e.to_string())
}
