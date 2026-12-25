// حساب‌یار — اپ بومی ویندوز (Tauri v2)
// UI کاملاً داخل exe تعبیه می‌شود (بدون URL، بدون پورت، بدون سرور HTTP).
// تمام ارتباط رابط کاربری با هسته Rust از طریق IPC است.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Emitter, WebviewUrl, WebviewWindowBuilder, Window};
use hesabyar::Core;

/// فراخوانی عمومی API — جایگزین fetch('/api/...')
#[tauri::command]
fn ipc(core: tauri::State<'_, Core>, method: String, path: String, token: String, body: String) -> Result<serde_json::Value, String> {
    let (status, json) = core.call(&method, &path, &token, body.as_bytes());
    if status == 401 { return Err("نشست پایان یافته؛ دوباره وارد شوید".into()); }
    Ok(serde_json::json!({ "status": status, "json": json }))
}

/// دانلود پشتیبان به‌عنوان base64 (بدون HTTP)
#[tauri::command]
fn backup_b64(core: tauri::State<'_, Core>, token: String) -> Result<String, String> {
    let (status, bytes, _) = core.call_bytes("GET", "/api/backup", &token, b"");
    if status != 200 { return Err("پشتیبان‌گیری ناموفق بود".into()); }
    Ok(b64_encode(&bytes))
}

/// ورود فایل اکسل: بایت‌ها به‌صورت base64 از رابط کاربری می‌آید
#[tauri::command]
fn xlsx_b64(core: tauri::State<'_, Core>, token: String, data: String) -> Result<serde_json::Value, String> {
    let bytes = b64_decode(&data).map_err(|e| e)?;
    let (status, json) = core.xlsx(&token, &bytes);
    if status != 200 { return Err(json.get("e").and_then(|x| x.as_str()).unwrap_or("خطا").to_string()); }
    Ok(json)
}

/// بازیابی فایل پشتیبان: بایت‌ها به‌صورت base64
#[tauri::command]
fn restore_b64(core: tauri::State<'_, Core>, token: String, data: String) -> Result<serde_json::Value, String> {
    let bytes = b64_decode(&data)?;
    let (status, json) = core.restore(&token, &bytes);
    if status != 200 { return Err(json.get("e").and_then(|x| x.as_str()).unwrap_or("خطا").to_string()); }
    Ok(json)
}

/// تأیید خروج از پنجره
#[tauri::command]
fn confirm_exit(window: Window) { let _ = window.destroy(); }

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = ((c[0] as u32) << 16) | ((c.get(1).copied().unwrap_or(0) as u32) << 8) | (c.get(2).copied().unwrap_or(0) as u32);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b { b'A'..=b'Z' => Some(b - b'A'), b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52), b'+' => Some(62), b'/' => Some(63), _ => None }
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for c in clean.chunks(4) {
        if c.len() < 2 { break; }
        let a = val(c[0]).ok_or("base64 نامعتبر")? as u32;
        let b = val(c[1]).ok_or("base64 نامعتبر")? as u32;
        let n = (a << 18) | (b << 12);
        out.push((n >> 16) as u8);
        if c.len() > 2 && c[2] != b'=' {
            let d = val(c[2]).ok_or("base64 نامعتبر")? as u32;
            let n = n | (d << 6);
            out.push((n >> 8) as u8);
            if c.len() > 3 && c[3] != b'=' {
                let e = val(c[3]).ok_or("base64 نامعتبر")? as u32;
                out.push((n | e) as u8);
            }
        }
    }
    Ok(out)
}

fn main() {
    // هسته بدون سرور HTTP — فقط DB و سرویس‌ها
    let opts = hesabyar::Options::embedded();
    let core = match hesabyar::init_core(&opts) {
        Some(c) => Core(c),
        None => { eprintln!("hesabyar: core init failed"); std::process::exit(1); }
    };

    let result = tauri::Builder::default()
        .manage(core)
        .invoke_handler(tauri::generate_handler![ipc, backup_b64, xlsx_b64, restore_b64, confirm_exit])
        .setup(move |app| {
            // UI تعبیه‌شده (frontendDist) — بدون آدرس localhost
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("حساب‌یار")
                .inner_size(1440.0, 880.0)
                .min_inner_size(1024.0, 680.0)
                .center()
                .build()?;
            let emit_win = win.clone();
            win.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = emit_win.emit("ask-close", ());
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(e) = result { eprintln!("hesabyar: {}", e); }
    let _ = hesabyar::update::apply_on_exit();
    std::process::exit(0);
}
