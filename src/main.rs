// حساب‌یار بازرگانی — نسخه‌ی قابل‌حمل (بدون نصب)
// خروجی: hesabyar.exe — با اجرا، سرور محلی بالا می‌آید و رابط در پنجره‌ی Edge/Chrome باز می‌شود.
//
// سوئیچ‌های اجرا:
//   --no-window   فقط سرور (بدون پنجره، بدون خروج خودکار) — مناسب اجرای طولانی‌مدت/سرویس
//   --no-exit     پنجره باز می‌شود ولی با بستن آن برنامه خاتمه نمی‌یابد
// متغیرهای محیطی: HESABYAR_PORT، HESABYAR_NO_EXIT=1، HESABYAR_IDLE_EXIT_MIN=<دقیقه>
//
// نسخه‌ی دسکتاپ با پنجره‌ی بومی: پوشه‌ی src-tauri
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let mut opts = if has("--no-window") {
        hesabyar::Options::server()
    } else {
        hesabyar::Options::browser()
    };
    if has("--no-exit") {
        opts.idle_exit = None;
    }
    hesabyar::run_with(opts);
    // اگر به‌روزرسانی دانلود شده باشد، همین حالا (پس از بسته‌شدن برنامه) جایگزین می‌شود
    let _ = hesabyar::update::apply_on_exit();
}
