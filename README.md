# حساب‌یار (`Hesabyar`) — نسخه **4.18.0**

نرم‌افزار حسابداری بازرگانی و تولیدی ویندوز — **Rust + SQLite + Tauri v2** — رابط کاملاً راست‌چین با فونت `Arad` و سیستم طراحی **کاشی (Kashi RTL)**.

- **کاملاً آفلاین و امن:** داده‌ها به‌صورت محلی در `%APPDATA%\Hesabyar\hesab.db` و `auth.db` ذخیره می‌شوند و پشتیبان خودکار روزانه در پوشه‌ی `Backups\` ثبت می‌گردد.
- **ارزش‌گذاری موجودی به روش FIFO (استاندارد حسابداری شماره ۸ / IAS 2):** صف لایه‌ای دقیق با حفظ باقیمانده گرد کردن روی آخرین واحد هر لایه (خطای صفر ریال) + مایگریشن ایمن و خودکار از نسخه‌های قبلی بدون دستکاری اسناد ثبت‌شده.
- **حالت دسکتاپ بومی (Tauri v2 بدون پورت و سرور HTTP):** ارتباط مستقیم از طریق IPC با هسته‌ی Rust، به همراه `CSP` سخت‌گیرانه.
- **سازگار با ویندوز ۷ تا ۱۱:** fallback کامل CSS برای `Chrome/Edge/WebView2 109` و بهینه‌سازی‌شده برای حجم بالای اسناد (`schema9.sql`).

---

## ویژگی‌های کلیدی نسخه 4.18.0

- **حسابداری بازرگانی و تولیدی (دو ماژول هم‌زمان):** خرید، فروش، برگشت از فروش/خرید، فاکتور چندقیمتی برای یک کالا، BOM، سفارش تولید، کاردرجریان و بهای تمام‌شده.
- **موتور محاسباتی FIFO + هسته اعتبارسنجی Rust (`src/accounting.rs`):** تراز سند، قفل دوره، سال مالی بسته، چک، پرداخت و محاسبه دقیق فاکتور در سمت Rust.
- **فاکتور، صورت‌حساب طرف‌حساب و دفتر معین مدرن:** قالب چاپی A4/PDF با ۴ کارت KPI، پشتیبانی از **لوگوی اختصاصی صاحب کسب‌وکار** در تنظیمات و چاپ گروهی فاکتورها.
- **مدیریت تب حرفه‌ای:** داشبورد همیشه به‌صورت یک تب ثابت است؛ در حین فاکتور زدن می‌توان فاکتور را در نوار پایین (`Dock`) نگه داشت و در تب دیگر کالا/طرف‌حساب اضافه کرد.
- **خزانه، چک‌ها، حقوق و دستمزد، اقساط، شرکا و سهام، فروش دیجی‌کالا (کمیسیون/پردازش کالابه‌کالا)، سامانه مودیان و مغایرت بانکی.**
- **امنیت و پایداری:** پارامتری بودن کوئری‌ها، XSS escaping (`esc()`)، `WAL` + `busy_timeout=15000`، `PRAGMA integrity_check` و بررسی `SHA-256` روی فایل‌های آپدیت.

---

## کلون و اجرای سریع (در هر سیستم)

```bash
git clone https://github.com/dev-503/hesabyiar.git
cd hesabyiar
```

### پیش‌نیازها
1. **Rust** از [rustup.rs](https://rustup.rs)
2. **Tauri CLI v2** (فقط برای ساخت نصاب ویندوز):
   ```powershell
   cargo install tauri-cli --version ^2 --locked
   ```
3. **ابزار لینک سبک (بدون نیاز به Visual Studio Build Tools سنگین):**
   - **LLVM** (`clang-cl.exe`, `lld-link.exe`, `llvm-lib.exe`, `llvm-rc.exe`) در `C:\Program Files\LLVM\bin`
   - **xwin** (`C:\Users\Iran\.cargo\bin\xwin.exe`) و کش CRT/SDK در `C:\Users\Iran\.xwin`
   - اسکریپت `tools\vsenv.bat` به‌صورت خودکار محیط `LLVM + xwin` را بارگذاری می‌کند.

### ساخت و اجرا
```powershell
# اجرای تست‌های واحد Rust
call tools\vsenv.bat && cargo test --lib

# ساخت نسخه نصاب ویندوز (NSIS)
.\tools\build-installer.bat
# خروجی: dist\Hesabyar_4.18.0_x64-setup.exe و dist\Hesabyar-Setup.exe
```

> اگر از محیط PowerShell استفاده می‌کنید:
> ```powershell
> cmd /c "call tools\vsenv.bat && cargo tauri build"
> ```

---

## تست‌ها و بنچمارک‌ها

```powershell
# صحت ساختار JS، SQLite، تریگرها، CSP و HTTPS
python tools\verify_prod.py

# صحت محاسبات چندقیمتی/تخفیف/مالیات/دیجی‌کالا، مایگریشن 4.15 → 4.18، امنیت، بکاپ/هم‌زمانی و A11y
python tools\test_accounting_suite.py

# تست حجم بالا (۵٬۱۰۰ سند / ۲۲٬۶۷۲ ردیف) و صحت صفر-اختلاف FIFO مطابق IAS 2
python tools\test_fifo_scale.py

# بنچمارک سرعت کوئری‌ها و EXPLAIN QUERY PLAN
python tools\bench_scale.py
```

---

## ساختار پروژه

| مسیر | توضیح |
|---|---|
| `src/lib.rs` | هسته مشترک Rust: اتصال SQLite، مایگریشن‌ها (`migrate`, `app_migrate`)، بکاپ، نشست‌ها و API/IPC |
| `src/accounting.rs` | موتور محاسبات فاکتور، اعتبارسنجی سند/پرداخت/چک/قفل دوره و تابع مرجع FIFO |
| `src/schema.sql` .. `src/schema9.sql` | اسکیمای کامل SQLite، تریگرهای تراز/انبار/تفصیلی و ایندکس‌های مقیاس‌پذیری |
| `src/license.rs`, `src/update.rs` | مدیریت لایسنس سخت‌افزاری و به‌روزرسانی ایمن `HTTPS` + `SHA-256` |
| `src-tauri/` | پوسته بومی Tauri v2 و تنظیمات `tauri.conf.json` (شامل CSP و NSIS) |
| `ui/index.html` | رابط کاربری یکپارچه RTL با فونت `Arad` و سیستم طراحی کاشی |
| `tools/` | اسکریپت‌های بیلد (`vsenv.bat`, `build-installer.bat`) و مجموعه‌های تست/بنچمارک |
| `RELEASE_NOTES_4.18.0.md` | یادداشت انتشار تجاری و چک‌لیست نسخه `4.18.0` |

---

## متغیرهای محیطی اختیاری

- `HESABYAR_PORT` — پورت سرور محلی در حالت قابل‌حمل (پیش‌فرض `47831`)
- `HESABYAR_NO_EXIT=1` — جلوگیری از خروج خودکار در حالت مرورگر
- `HESABYAR_NO_UPDATE=1` — غیرفعال‌سازی بررسی خودکار آپدیت
