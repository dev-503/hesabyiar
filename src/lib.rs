// حساب‌یار بازرگانی — هسته‌ی Rust
// یک سرور HTTP محلی (فقط 127.0.0.1) + SQLite؛ رابط کاربری در پنجره‌ی برنامه‌ی Edge/Chrome
// یا در پنجره‌ی بومی WebView2 (نسخه‌ی دسکتاپ در src-tauri) باز می‌شود.
// اصول کارایی: WAL، اتصال جدا برای خواندن (query_only)، Prepared Statement کش‌شده با پارامتر،
// تراکنش دسته‌ای (/api/tx)، سقف تعداد ردیف خروجی، ایندکس‌ها و جداول خلاصه در schema.sql.

pub mod accounting;
pub mod license;
pub mod update;

use rusqlite::{
    params_from_iter, types::Value, types::ValueRef, Connection, DatabaseName, OpenFlags,
};
use serde_json::{json, Map, Value as J};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server};


pub const PORT: u16 = 47831;

/// پورت واقعی سرور؛ با متغیر محیطی HESABYAR_PORT قابل تغییر است (برای اجرای چند نمونه/آزمایش).
pub fn port() -> u16 {
    std::env::var("HESABYAR_PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|p| *p > 0)
        .unwrap_or(PORT)
}
const SCHEMA: &str = include_str!("schema.sql");
const SCHEMA2: &str = include_str!("schema2.sql");
const SCHEMA3: &str = include_str!("schema3.sql");
const SCHEMA4: &str = include_str!("schema4.sql");
const SCHEMA5: &str = include_str!("schema5.sql");
const SCHEMA6: &str = include_str!("schema6.sql");
const SCHEMA7: &str = include_str!("schema7.sql");
const SCHEMA8: &str = include_str!("schema8.sql");
const SCHEMA9: &str = include_str!("schema9.sql");
const INDEX_HTML: &str = include_str!("../ui/index.html");
const FONT: &[u8] = include_bytes!("../ui/Arad-VF.woff2");
const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
const MAX_JSON: u64 = 32 << 20;
const MAX_RESTORE: u64 = 2 << 30;
const DEFAULT_MAX_ROWS: usize = 5000;
const HARD_MAX_ROWS: usize = 100_000;
const RD_CONNS: usize = 3; // تعداد اتصال‌های خواندن (استخر چرخشی)

struct Session {
    user: String,
    role: String,
    exp: Instant,
}

pub struct App {
    db: Mutex<Connection>,           // نوشتن (یک اتصال، تراکنش‌های دسته‌ای)
    rdb: Vec<Mutex<Connection>>,     // خواندن؛ استخر کوچک (query_only) برای اجرای موازی کوئری‌ها
    rnext: AtomicUsize,              // انتخاب چرخشی اتصال خواندن
    auth: Mutex<Connection>,         // کاربران؛ جدا از داده‌ی حسابداری تا از کوئری آزاد دیده نشود
    sessions: Mutex<HashMap<String, Session>>,
    fails: Mutex<HashMap<String, (u32, Instant)>>,
    last_ping: Mutex<Option<Instant>>,
    dir: PathBuf,
}

pub enum Reply {
    Json(u16, J),
    Bytes(Vec<u8>, &'static str, Option<String>),
    NoContent,
}

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// گرفتن یکی از اتصال‌های خواندن (چرخشی) تا کوئری‌های موازیِ رابط کاربری پشت یک قفل نمانند.
fn read_conn(app: &Arc<App>) -> MutexGuard<'_, Connection> {
    let i = app.rnext.fetch_add(1, Ordering::Relaxed) % app.rdb.len();
    lk(&app.rdb[i])
}

fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    let p = Path::new(&base).join("Hesabyar");
    let _ = fs::create_dir_all(&p);
    p
}

fn log(dir: &Path, msg: &str) {
    let path = dir.join("hesab.log");
    // چرخش ساده‌ی لاگ تا فایل در اجرای طولانی‌مدت بی‌نهایت رشد نکند
    if let Ok(m) = fs::metadata(&path) {
        if m.len() > (2 << 20) {
            let _ = fs::rename(&path, dir.join("hesab.old.log"));
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{}] {}", t, msg);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn rand_hex(n: usize) -> String {
    let mut buf = vec![0u8; n];
    let _ = getrandom::getrandom(&mut buf);
    hex(&buf)
}

// رمزنگاری: SHA-256 تکرارشونده با نمک (۱۲۰ هزار دور)
fn hash_pw(pw: &str, salt: &str) -> String {
    let mut d: Vec<u8> = Sha256::digest(format!("{}:{}", salt, pw).as_bytes()).to_vec();
    for _ in 0..120_000 {
        let mut h = Sha256::new();
        h.update(&d);
        h.update(salt.as_bytes());
        h.update(pw.as_bytes());
        d = h.finalize().to_vec();
    }
    hex(&d)
}

fn same(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

// ------------------------------------------------------------ دیتابیس
fn tune(c: &Connection, query_only: bool) -> rusqlite::Result<()> {
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=15000;
         PRAGMA temp_store=MEMORY;
         PRAGMA cache_size=-65536;
         PRAGMA mmap_size=268435456;
         PRAGMA wal_autocheckpoint=1000;
         PRAGMA journal_size_limit=67108864;",
    )?;
    if query_only {
        c.execute_batch("PRAGMA query_only=ON;")?;
    }
    Ok(())
}

fn open_data(path: &Path, query_only: bool) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    tune(&c, query_only)?;
    c.set_prepared_statement_cache_capacity(256);
    Ok(c)
}

fn migrate(c: &mut Connection) -> rusqlite::Result<()> {
    let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v < 1 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.execute_batch("PRAGMA user_version=1;")?;
        tx.commit()?;
    }
    if v < 2 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA2)?;
        tx.execute_batch("PRAGMA user_version=2;")?;
        tx.commit()?;
    }
    if v < 3 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA3)?;
        tx.execute_batch("PRAGMA user_version=3;")?;
        tx.commit()?;
    }
    if v < 4 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA4)?;
        tx.execute_batch("PRAGMA user_version=4;")?;
        tx.commit()?;
    }
    if v < 5 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA5)?;
        tx.execute_batch("PRAGMA user_version=5;")?;
        tx.commit()?;
    }
    if v < 6 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA6)?;
        tx.execute_batch("PRAGMA user_version=6;")?;
        tx.commit()?;
    }
    if v < 7 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA7)?;
        tx.execute_batch("PRAGMA user_version=7;")?;
        tx.commit()?;
    }
    if v < 8 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA8)?;
        tx.execute_batch("PRAGMA user_version=8;")?;
        tx.commit()?;
    }
    if v < 9 {
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA9)?;
        tx.execute_batch("PRAGMA user_version=9;")?;
        tx.commit()?;
    }
    Ok(())
}

fn open_auth(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS users(
           u TEXT PRIMARY KEY, salt TEXT NOT NULL, hash TEXT NOT NULL,
           role TEXT NOT NULL CHECK(role IN ('admin','accountant','warehouse')),
           name TEXT, created TEXT DEFAULT (datetime('now','localtime'))
         ) WITHOUT ROWID;",
    )?;
    Ok(c)
}

fn emsg(e: &rusqlite::Error) -> String {
    let m = match e {
        rusqlite::Error::SqliteFailure(_, Some(m)) => m.clone(),
        other => other.to_string(),
    };
    if m.contains("UNIQUE constraint failed") {
        format!(
            "مقدار تکراری است ({})",
            m.replace("UNIQUE constraint failed: ", "")
        )
    } else if m.contains("FOREIGN KEY constraint failed") {
        "این رکورد در جای دیگری استفاده شده یا مرجع آن موجود نیست".to_string()
    } else if m.contains("CHECK constraint failed") {
        format!(
            "مقدار نامعتبر ({})",
            m.replace("CHECK constraint failed: ", "")
        )
    } else if m.contains("NOT NULL constraint failed") {
        format!(
            "فیلد الزامی خالی است ({})",
            m.replace("NOT NULL constraint failed: ", "")
        )
    } else if m.contains("database is locked") || m.contains("database table is locked") {
        "پایگاه‌داده موقتاً در حال پردازش است؛ لطفاً چند لحظه بعد دوباره تلاش کنید".to_string()
    } else {
        m
    }
}

fn to_value(j: &J) -> Value {
    match j {
        J::Null => Value::Null,
        J::Bool(b) => Value::Integer(*b as i64),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Real(n.as_f64().unwrap_or(0.0)),
        },
        J::String(s) => Value::Text(s.clone()),
        other => Value::Text(other.to_string()),
    }
}

fn vref_json(v: ValueRef) -> J {
    match v {
        ValueRef::Null => J::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(J::Number)
            .unwrap_or(J::Null),
        ValueRef::Text(t) => J::String(String::from_utf8_lossy(t).to_string()),
        ValueRef::Blob(_) => J::Null,
    }
}

// ------------------------------------------------------------ کوئری فقط‌خواندنی
fn run_query(conn: &Connection, sql: &str, params: &[J], max: usize) -> Result<J, String> {
    let t = sql.trim_start().to_lowercase();
    if !(t.starts_with("select") || t.starts_with("with")) {
        return Err("فقط SELECT مجاز است".into());
    }
    let mut stmt = conn.prepare_cached(sql).map_err(|e| emsg(&e))?;
    if !stmt.readonly() {
        return Err("فقط SELECT مجاز است".into());
    }
    let cols: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let mut rows = stmt
        .query(params_from_iter(params.iter().map(to_value)))
        .map_err(|e| emsg(&e))?;
    let mut out: Vec<J> = Vec::new();
    let mut truncated = false;
    while let Some(r) = rows.next().map_err(|e| emsg(&e))? {
        if out.len() >= max {
            truncated = true;
            break;
        }
        let mut m = Map::new();
        for (i, c) in cols.iter().enumerate() {
            let v = r.get_ref(i).map_err(|e| emsg(&e))?;
            m.insert(c.clone(), vref_json(v));
        }
        out.push(J::Object(m));
    }
    Ok(json!({ "rows": out, "truncated": truncated }))
}

// ------------------------------------------------------------ تراکنش دسته‌ای
fn can_write(role: &str, table: &str, scope: &str) -> bool {
    if table == "audit_log" {
        return false;
    }
    match role {
        "admin" => true,
        "accountant" => table != "settings" && table != "fiscal_years",
        "warehouse" => {
            scope == "stock"
                && matches!(
                    table,
                    "documents"
                        | "doc_lines"
                        | "stock_moves"
                        | "vouchers"
                        | "voucher_lines"
                        | "products"
                        | "warehouses"
                        | "boms"
                        | "bom_lines"
                        | "prod_orders"
                        | "prod_issues"
                        | "prod_costs"
                        | "prod_receipts"
                        | "prod_order_cost"
                        | "consignments"
                        | "transfers"
                        | "transfer_lines"
                        | "operations"
                        | "operation_items"
                )
        }
        _ => false,
    }
}

fn load_schema(c: &Connection) -> rusqlite::Result<HashMap<String, HashSet<String>>> {
    let mut m = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    {
        let mut st = c.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            names.push(r.get(0)?);
        }
    }
    for n in names {
        let mut cols = HashSet::new();
        let mut st = c.prepare(&format!("PRAGMA table_info(\"{}\")", n))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let cn: String = r.get(1)?;
            cols.insert(cn);
        }
        m.insert(n, cols);
    }
    Ok(m)
}

// مقدار "@N" یعنی شناسه‌ی نتیجه‌ی عملیات N‌ام همین دسته
fn resolve(j: &J, ids: &[i64]) -> Result<Value, String> {
    if let J::String(s) = j {
        if let Some(rest) = s.strip_prefix('@') {
            if let Ok(n) = rest.parse::<usize>() {
                return ids
                    .get(n)
                    .map(|v| Value::Integer(*v))
                    .ok_or_else(|| "ارجاع نامعتبر".to_string());
            }
        }
    }
    Ok(to_value(j))
}

fn run_tx(
    conn: &mut Connection,
    ops: &[J],
    user: &str,
    role: &str,
    scope: &str,
) -> Result<Vec<i64>, String> {
    if ops.is_empty() || ops.len() > 20000 {
        return Err("تعداد عملیات نامعتبر".into());
    }
    let schema = load_schema(conn).map_err(|e| emsg(&e))?;
    let tx = conn.transaction().map_err(|e| emsg(&e))?;
    let mut ids: Vec<i64> = Vec::with_capacity(ops.len());
    let mut touched: HashSet<String> = HashSet::new();
    for (i, op) in ops.iter().enumerate() {
        let kind = op["op"].as_str().unwrap_or("");
        let table = op["table"].as_str().unwrap_or("");
        let cols_ok = schema
            .get(table)
            .ok_or_else(|| format!("جدول نامعتبر: {}", table))?;
        if !can_write(role, table, scope) {
            return Err("دسترسی ندارید".into());
        }
        touched.insert(table.to_string());
        let empty = Map::new();
        let row = op["row"].as_object().unwrap_or(&empty);
        let wh = op["where"].as_object().unwrap_or(&empty);
        for k in row.keys().chain(wh.keys()) {
            if !cols_ok.contains(k) {
                return Err(format!("ستون نامعتبر: {}.{}", table, k));
            }
        }
        if let Err(e) = accounting::guard_tx_op(&tx, kind, table, row) {
            return Err(format!("{} (عملیات {})", e, i + 1));
        }
        let res: Result<i64, String> = (|| -> Result<i64, String> {
            match kind {
                "insert" | "replace" => {
                    if row.is_empty() {
                        return Err("ردیف خالی".into());
                    }
                    let names: Vec<&String> = row.keys().collect();
                    let sql = format!(
                        "INSERT {} INTO \"{}\" ({}) VALUES ({})",
                        if kind == "replace" { "OR REPLACE" } else { "" },
                        table,
                        names
                            .iter()
                            .map(|n| format!("\"{}\"", n))
                            .collect::<Vec<_>>()
                            .join(","),
                        vec!["?"; names.len()].join(",")
                    );
                    let mut vals = Vec::new();
                    for n in &names {
                        vals.push(resolve(&row[n.as_str()], &ids)?);
                    }
                    let mut st = tx.prepare_cached(&sql).map_err(|e| emsg(&e))?;
                    st.execute(params_from_iter(vals)).map_err(|e| emsg(&e))?;
                    Ok(tx.last_insert_rowid())
                }
                "update" | "delete" => {
                    let mut conds: Vec<String> = Vec::new();
                    let mut wvals: Vec<Value> = Vec::new();
                    if let Some(idv) = op.get("id") {
                        conds.push("\"id\"=?".into());
                        wvals.push(resolve(idv, &ids)?);
                    }
                    for (k, v) in wh.iter() {
                        if v.is_null() {
                            conds.push(format!("\"{}\" IS NULL", k));
                        } else {
                            conds.push(format!("\"{}\"=?", k));
                            wvals.push(resolve(v, &ids)?);
                        }
                    }
                    if conds.is_empty() {
                        return Err("شرط الزامی است".into());
                    }
                    let mut vals: Vec<Value> = Vec::new();
                    let sql = if kind == "update" {
                        if row.is_empty() {
                            return Err("ردیف خالی".into());
                        }
                        let mut sets = Vec::new();
                        for (k, v) in row.iter() {
                            sets.push(format!("\"{}\"=?", k));
                            vals.push(resolve(v, &ids)?);
                        }
                        format!(
                            "UPDATE \"{}\" SET {} WHERE {}",
                            table,
                            sets.join(","),
                            conds.join(" AND ")
                        )
                    } else {
                        format!("DELETE FROM \"{}\" WHERE {}", table, conds.join(" AND "))
                    };
                    vals.extend(wvals);
                    let mut st = tx.prepare_cached(&sql).map_err(|e| emsg(&e))?;
                    let n = st.execute(params_from_iter(vals)).map_err(|e| emsg(&e))?;
                    Ok(n as i64)
                }
                _ => Err("عملیات نامعتبر".into()),
            }
        })();
        match res {
            Ok(v) => {
                // update/delete با id: همان id قابل ارجاع می‌ماند؛ در غیر این صورت تعداد ردیف‌های اثرپذیرفته
                let same_id = op.get("id").and_then(|x| match resolve(x, &ids) {
                    Ok(Value::Integer(n)) => Some(n),
                    _ => None,
                });
                ids.push(same_id.unwrap_or(v));
            }
            Err(e) => return Err(format!("{} (عملیات {})", e, i + 1)),
        }
    }
    let mut tl: Vec<String> = touched.into_iter().collect();
    tl.sort();
    let mut c_ins = 0usize;
    let mut c_upd = 0usize;
    let mut c_del = 0usize;
    let mut notes: Vec<String> = Vec::new();
    for op in ops {
        match op["op"].as_str().unwrap_or("") {
            "insert" | "replace" => c_ins += 1,
            "update" => c_upd += 1,
            "delete" => c_del += 1,
            _ => {}
        }
        let tbl = op["table"].as_str().unwrap_or("");
        if matches!(tbl, "documents" | "vouchers" | "cheques") {
            if let Some(row) = op["row"].as_object() {
                if let Some(k) = row.get("kind").and_then(|v| v.as_str()) {
                    notes.push(format!("{}:{}", tbl, k));
                }
            }
        }
    }
    notes.sort();
    notes.dedup();
    let detail = if notes.is_empty() {
        format!("{} عملیات (+{} / ~{} / -{}) روی {}", ops.len(), c_ins, c_upd, c_del, tl.join(","))
    } else {
        format!("{} عملیات (+{} / ~{} / -{}) روی {} [{}]", ops.len(), c_ins, c_upd, c_del, tl.join(","), notes.join(","))
    };
    tx.execute(
        "INSERT INTO audit_log(user,action,detail) VALUES (?1,?2,?3)",
        rusqlite::params![user, "tx", detail],
    )
    .map_err(|e| emsg(&e))?;
    tx.commit().map_err(|e| emsg(&e))?;
    Ok(ids)
}

// ------------------------------------------------------------ خواندن فایل اکسل
/// اولین شیتِ فایل اکسل (xlsx/xls/ods) را به سطرهای متنی تبدیل می‌کند.
/// فقط خواندن است؛ درج داده‌ها از همان مسیر `/api/tx` انجام می‌شود تا کنترل نقش‌ها و اعتبارسنجی حفظ شود.
fn parse_xlsx(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    use calamine::{open_workbook_auto_from_rs, Reader, Sheets};
    let cur = Cursor::new(bytes.to_vec());
    let mut wb: Sheets<_> = open_workbook_auto_from_rs(cur)
        .map_err(|e| format!("فایل اکسل قابل خواندن نیست: {}", e))?;
    let names: Vec<String> = wb.sheet_names().to_owned();
    let name = names.first().cloned().ok_or_else(|| "فایلی بدون شیت است".to_string())?;
    let range = wb.worksheet_range(&name).map_err(|e| e.to_string())?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in range.rows() {
        let cells: Vec<String> = row.iter().map(|c| c.to_string().trim().to_string()).collect();
        if cells.iter().all(|c| c.is_empty()) {
            continue;
        }
        rows.push(cells);
        if rows.len() > 20_000 {
            return Err("تعداد ردیف‌های فایل بیش از حد مجاز است".into());
        }
    }
    if rows.is_empty() {
        return Err("فایل خالی است".into());
    }
    let head = rows.remove(0);
    Ok((head, rows))
}

// ------------------------------------------------------------ نگهداری
fn maint(conn: &mut Connection, action: &str) -> Result<J, String> {
    let one = |c: &Connection, sql: &str| -> i64 {
        c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(-1)
    };
    const BAL_DIFF: &str = "SELECT COUNT(*) FROM (
        SELECT year_id,account_id,party_id,bank_id,SUM(d) d,SUM(c) c FROM (
          SELECT v.year_id AS year_id,l.account_id AS account_id,COALESCE(l.party_id,0) AS party_id,COALESCE(l.bank_id,0) AS bank_id,l.debit AS d,l.credit AS c
            FROM voucher_lines l JOIN vouchers v ON v.id=l.voucher_id WHERE v.status='posted'
          UNION ALL SELECT year_id,account_id,party_id,bank_id,-debit,-credit FROM bal_summary)
        GROUP BY 1,2,3,4 HAVING SUM(d)<>0 OR SUM(c)<>0)";
    const STOCK_DIFF: &str = "SELECT COUNT(*) FROM (
        SELECT product_id,warehouse_id,SUM(q) q,SUM(v) v FROM (
          SELECT product_id,warehouse_id,qty AS q,value AS v FROM stock_moves
          UNION ALL SELECT product_id,warehouse_id,-qty,-value FROM stock_bal)
        GROUP BY 1,2 HAVING ABS(SUM(q))>0.000001 OR SUM(v)<>0)";
    match action {
        "check" => {
            let integrity: String = conn
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))
                .unwrap_or_else(|_| "error".into());
            let fk = one(conn, "SELECT COUNT(*) FROM pragma_foreign_key_check");
            let unbalanced = one(
                conn,
                "SELECT COUNT(*) FROM (SELECT v.id FROM vouchers v JOIN voucher_lines l ON l.voucher_id=v.id WHERE v.status='posted' GROUP BY v.id HAVING SUM(l.debit)<>SUM(l.credit))",
            );
            Ok(
                json!({ "integrity": integrity, "fk": fk, "unbalanced": unbalanced,
                       "bal_diff": one(conn, BAL_DIFF), "stock_diff": one(conn, STOCK_DIFF) }),
            )
        }
        "rebuild" => {
            let tx = conn.transaction().map_err(|e| emsg(&e))?;
            tx.execute_batch(
                "DELETE FROM bal_summary;
                 INSERT INTO bal_summary(year_id,account_id,party_id,bank_id,debit,credit)
                   SELECT v.year_id,l.account_id,COALESCE(l.party_id,0),COALESCE(l.bank_id,0),SUM(l.debit),SUM(l.credit)
                   FROM voucher_lines l JOIN vouchers v ON v.id=l.voucher_id WHERE v.status='posted'
                   GROUP BY v.year_id,l.account_id,COALESCE(l.party_id,0),COALESCE(l.bank_id,0);
                 DELETE FROM stock_bal;
                 INSERT INTO stock_bal(product_id,warehouse_id,qty,value)
                   SELECT product_id,warehouse_id,SUM(qty),SUM(value) FROM stock_moves GROUP BY product_id,warehouse_id;",
            )
            .map_err(|e| emsg(&e))?;
            tx.commit().map_err(|e| emsg(&e))?;
            Ok(json!({ "ok": true }))
        }
        "optimize" => {
            conn.execute_batch("ANALYZE; PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);")
                .map_err(|e| emsg(&e))?;
            Ok(json!({ "ok": true }))
        }
        _ => Err("عملیات نامعتبر".into()),
    }
}

fn backup_to(conn: &Connection, path: &Path) -> Result<(), String> {
    let _ = fs::remove_file(path);
    let p = path.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{}'", p))
        .map_err(|e| emsg(&e))
}

fn iran_date_str() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let z = ((secs + 12600) / 86400) as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn mirror_backup_file(c: &Connection, dir: &Path, src: &Path) {
    let mirror: String = c
        .query_row("SELECT value FROM settings WHERE key='backup_mirror_dir'", [], |r| r.get(0))
        .unwrap_or_default();
    let mdir = mirror.trim();
    if mdir.is_empty() {
        return;
    }
    let mp = Path::new(mdir);
    if let Err(e) = fs::create_dir_all(mp) {
        log(dir, &format!("backup_mirror mkdir {}: {}", mdir, e));
        return;
    }
    if let Some(name) = src.file_name() {
        if let Err(e) = fs::copy(src, mp.join(name)) {
            log(dir, &format!("backup_mirror copy {}: {}", mdir, e));
        }
    }
}

fn auto_backup(dir: &Path, db_path: &Path) {
    let c = match Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(c) => c,
        Err(e) => {
            log(dir, &format!("auto_backup open: {}", e));
            return;
        }
    };
    let enabled: String = c
        .query_row("SELECT value FROM settings WHERE key='auto_backup'", [], |r| r.get(0))
        .unwrap_or_else(|_| "1".into());
    if enabled == "0" {
        return;
    }
    let keep: usize = c
        .query_row("SELECT value FROM settings WHERE key='backup_keep'", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(14)
        .max(1);
    let bdir = dir.join("Backups");
    let _ = fs::create_dir_all(&bdir);
    let target = bdir.join(format!("auto-{}.db", iran_date_str()));
    if target.exists() {
        return;
    }
    if let Err(e) = backup_to(&c, &target) {
        log(dir, &format!("auto_backup: {}", e));
    } else {
        mirror_backup_file(&c, dir, &target);
    }
    // نگه‌داری N نسخه‌ی خودکار آخر مطابق تنظیمات کاربر
    let mut files: Vec<PathBuf> = fs::read_dir(&bdir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().starts_with("auto-") && n.to_string_lossy().ends_with(".db"))
            .unwrap_or(false)
    });
    files.sort();
    while files.len() > keep {
        let _ = fs::remove_file(files.remove(0));
    }
}

fn restore_db(app: &Arc<App>, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 100 || &bytes[..15] != b"SQLite format 3" {
        return Err("فایل SQLite معتبر نیست".into());
    }
    let tmp = app.dir.join(format!("restore-{}.tmp", rand_hex(6)));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    {
        let c = match Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(emsg(&e));
            }
        };
        let ok: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap_or_else(|_| "error".into());
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('documents','vouchers','accounts','voucher_lines')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if ok != "ok" || n != 4 {
            let _ = fs::remove_file(&tmp);
            return Err("فایل پشتیبان سالم یا مربوط به حساب‌یار نیست".into());
        }
    }
    let day = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut w = lk(&app.db);
    let _ = fs::create_dir_all(app.dir.join("Backups"));
    let _ = backup_to(
        &w,
        &app.dir
            .join("Backups")
            .join(format!("before-restore-{}.db", day)),
    );
    let rres = w.restore(
        DatabaseName::Main,
        &tmp,
        None::<fn(rusqlite::backup::Progress)>,
    );
    let _ = fs::remove_file(&tmp);
    rres.map_err(|e| emsg(&e))?;
    let _ = tune(&w, false);
    if let Err(e) = migrate(&mut w) {
        log(&app.dir, &format!("restore migrate: {}", e));
    }
    if let Err(e) = app_migrate(&w) {
        log(&app.dir, &format!("restore app_migrate: {}", e));
    }
    drop(w);
    let db_path = app.dir.join("hesab.db");
    // همه‌ی اتصال‌های خواندن به فایل تازه بازیابی‌شده وصل می‌شوند
    for m in app.rdb.iter() {
        if let Ok(r) = open_data(&db_path, true) {
            *lk(m) = r;
        }
    }
    Ok(())
}

// ------------------------------------------------------------ مسیرها
impl Reply {
    /// تبدیل به (وضعیت، بدنه‌ی JSON) برای لایه IPC / Tauri
    pub fn into_json(self) -> (u16, J) {
        match self {
            Reply::Json(code, v) => (code, v),
            Reply::Bytes(_, _, _) => (200, json!({})),
            Reply::NoContent => (204, json!({})),
        }
    }
    pub fn into_bytes(self) -> (u16, Vec<u8>, Option<String>) {
        match self {
            Reply::Json(code, v) => (code, v.to_string().into_bytes(), None),
            Reply::Bytes(b, _, d) => (200, b, d),
            Reply::NoContent => (204, Vec::new(), None),
        }
    }
}

fn err(code: u16, m: &str) -> Reply {
    Reply::Json(code, json!({ "e": m }))
}

fn count_users(a: &Connection) -> i64 {
    a.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .unwrap_or(0)
}

fn valid_user(u: &str) -> bool {
    u.len() >= 3 && u.len() <= 24 && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn new_session(app: &Arc<App>, u: &str, role: &str) -> String {
    let t = rand_hex(24);
    let mut s = lk(&app.sessions);
    let now = Instant::now();
    s.retain(|_, v| v.exp > now);
    s.insert(
        t.clone(),
        Session {
            user: u.to_string(),
            role: role.to_string(),
            exp: now + SESSION_TTL,
        },
    );
    t
}

pub fn dispatch(
    app: &Arc<App>,
    method: &str,
    path: &str,
    query: &str,
    token: &str,
    body: &[u8],
) -> Reply {
    let is_post = method == "POST";
    let bj: J = if is_post && !body.is_empty() && path != "/api/restore" && path != "/api/xlsx" {
        match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(_) => return err(400, "درخواست نامعتبر"),
        }
    } else {
        J::Null
    };
    match (method, path) {
        ("GET", "/api/ping") => {
            *lk(&app.last_ping) = Some(Instant::now());
            return Reply::NoContent;
        }
        ("GET", "/api/status") => {
            let n = count_users(&lk(&app.auth));
            return Reply::Json(
                200,
                json!({ "setup": n == 0, "v": env!("CARGO_PKG_VERSION") }),
            );
        }
        ("POST", "/api/setup") => {
            let a = lk(&app.auth);
            if count_users(&a) != 0 {
                return err(403, "راه‌اندازی اولیه قبلاً انجام شده است");
            }
            let u = bj["u"].as_str().unwrap_or("");
            let p = bj["p"].as_str().unwrap_or("");
            if !valid_user(u) || p.chars().count() < 6 {
                return err(
                    400,
                    "نام کاربری (۳ تا ۲۴ حرف لاتین) یا رمز (حداقل ۶ نویسه) نامعتبر است",
                );
            }
            let salt = rand_hex(12);
            let h = hash_pw(p, &salt);
            let nm = bj["name"].as_str().unwrap_or(u);
            if let Err(e) = a.execute(
                "INSERT INTO users(u,salt,hash,role,name) VALUES (?1,?2,?3,'admin',?4)",
                rusqlite::params![u, salt, h, nm],
            ) {
                return err(500, &emsg(&e));
            }
            drop(a);
            let t = new_session(app, u, "admin");
            return Reply::Json(200, json!({ "t": t, "u": u, "r": "admin", "name": nm }));
        }
        ("POST", "/api/login") => {
            let u = bj["u"].as_str().unwrap_or("").to_string();
            let p = bj["p"].as_str().unwrap_or("").to_string();
            {
                let f = lk(&app.fails);
                if let Some((n, t)) = f.get(&u) {
                    if *n >= 5 && t.elapsed() < Duration::from_secs(300) {
                        return err(429, "تلاش بیش از حد؛ چند دقیقه دیگر دوباره تلاش کنید");
                    }
                }
            }
            let row: Option<(String, String, String, String)> = lk(&app.auth)
                .query_row(
                    "SELECT salt,hash,role,COALESCE(name,u) FROM users WHERE u=?1",
                    [&u],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();
            let ok = match &row {
                Some((salt, h, _, _)) => same(&hash_pw(&p, salt), h),
                None => {
                    let _ = hash_pw(&p, "x"); // زمان پاسخ را یکسان نگه می‌دارد
                    false
                }
            };
            if !ok {
                let mut f = lk(&app.fails);
                if f.len() > 1000 {
                    f.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(300));
                }
                let e = f.entry(u).or_insert((0, Instant::now()));
                if e.1.elapsed() > Duration::from_secs(300) {
                    *e = (0, Instant::now());
                }
                e.0 += 1;
                e.1 = Instant::now();
                return err(401, "نام کاربری یا رمز عبور اشتباه است");
            }
            lk(&app.fails).remove(&u);
            let (_, _, role, name) = row.unwrap();
            let t = new_session(app, &u, &role);
            return Reply::Json(200, json!({ "t": t, "u": u, "r": role, "name": name }));
        }
        // =========================================================
        // لایسنس و وضعیت آپدیت — مسیرهای عمومی (پیش از ورود هم در دسترس است)
        // =========================================================
        ("GET", "/api/license/status") => {
            let cached = license::get_license_cache();
            return match cached {
                Some(c) => {
                    let days = license::days_until_expiry(&c.claims);
                    let warn = days.map(|d| d <= 14).unwrap_or(false);
                    Reply::Json(200, json!({
                        "licensed": true,
                        "needs_online": c.needs_online,
                        "key_hint": mask_key(&c.claims.lic),
                        "type": c.claims.kind,
                        "type_fa": license::kind_to_fa(&c.claims.kind),
                        "plan": c.claims.plan,
                        "expires_at": c.claims.exp,
                        "days_left": days,
                        "expiry_warning": warn,
                        "features": c.claims.features,
                        "max_devices": c.claims.max_devices,
                        "last_online": license::load_state().map(|s| s.last_online).unwrap_or(0),
                        "device_id": license::device_id(),
                        "degraded": license::is_degraded(),
                        "update": update::get_staged().map(|s| json!({
                            "version": s.info.version,
                            "mandatory": s.info.mandatory,
                            "notes": s.info.notes,
                        })),
                    }))
                }
                None => Reply::Json(200, json!({
                    "licensed": false,
                    "device_id": license::device_id(),
                    "degraded": license::is_degraded(),
                    "update": update::get_staged().map(|s| json!({
                        "version": s.info.version,
                        "mandatory": s.info.mandatory,
                        "notes": s.info.notes,
                    })),
                })),
            };
        }
        ("POST", "/api/license/activate") => {
            let key = bj["key"].as_str().unwrap_or("").trim().to_uppercase();
            if key.is_empty() {
                return err(400, "کلید لایسنس وارد نشده است");
            }
            return match license::activate(&key) {
                Ok(token) => {
                    let st = license::load_state();
                    let seen = st.as_ref().map(|s| s.seen).unwrap_or(0).max(license::now_secs());
                    match license::check_local(&token, seen) {
                        license::LicenseState::Valid(claims) => {
                            let _ = license::save_state(&key, &token, seen, license::now_secs());
                            license::set_license_cache(claims.clone(), false);
                            license::clear_degrade();
                            license::send_telemetry_event("license_activated", J::Null, Some(&key));
                            Reply::Json(200, json!({
                                "ok": true,
                                "type": claims.kind,
                                "type_fa": license::kind_to_fa(&claims.kind),
                                "expires_at": claims.exp,
                                "days_left": license::days_until_expiry(&claims),
                            }))
                        }
                        license::LicenseState::NeedsOnlineCheck(claims) => {
                            let _ = license::save_state(&key, &token, seen, license::now_secs());
                            license::set_license_cache(claims.clone(), true);
                            license::clear_degrade();
                            license::send_telemetry_event("license_activated", J::Null, Some(&key));
                            Reply::Json(200, json!({
                                "ok": true,
                                "needs_online": true,
                                "type": claims.kind,
                                "type_fa": license::kind_to_fa(&claims.kind),
                                "expires_at": claims.exp,
                                "days_left": license::days_until_expiry(&claims),
                            }))
                        }
                        license::LicenseState::Invalid(reason) => {
                            err(400, &format!("توکن دریافتی نامعتبر است: {}", reason))
                        }
                    }
                }
                Err(ref e) if e.is_license_error() => {
                    let msg = e.code().map(license::error_code_to_fa).unwrap_or("خطای ناشناخته");
                    err(403, msg)
                }
                Err(license::ApiError::Network(msg)) => {
                    err(503, &format!("اتصال به سرور لایسنس ممکن نیست: {}", msg))
                }
                Err(_) => err(503, "اتصال به سرور لایسنس ممکن نیست. بعداً تلاش کنید."),
            };
        }
        ("POST", "/api/license/import") => {
            let text = bj["text"].as_str().unwrap_or("");
            if text.is_empty() {
                return err(400, "متن فایل لایسنس وارد نشده است");
            }
            let st = license::load_state();
            let seen = st.as_ref().map(|s| s.seen).unwrap_or(0).max(license::now_secs());
            return match license::import_license_file(text, seen) {
                license::LicenseState::Valid(claims) => {
                    let _ = license::save_state(&claims.lic, text.trim(), seen, license::now_secs());
                    license::set_license_cache(claims.clone(), false);
                    license::clear_degrade();
                    Reply::Json(200, json!({
                        "ok": true,
                        "type": claims.kind,
                        "type_fa": license::kind_to_fa(&claims.kind),
                        "expires_at": claims.exp,
                    }))
                }
                license::LicenseState::NeedsOnlineCheck(claims) => {
                    let _ = license::save_state(&claims.lic, text.trim(), seen, 0);
                    license::set_license_cache(claims.clone(), true);
                    license::clear_degrade();
                    Reply::Json(200, json!({
                        "ok": true,
                        "needs_online": true,
                        "type": claims.kind,
                        "type_fa": license::kind_to_fa(&claims.kind),
                        "expires_at": claims.exp,
                    }))
                }
                license::LicenseState::Invalid(reason) => {
                    let msg = match reason {
                        "wrong_device" => "این فایل لایسنس برای دستگاه دیگری صادر شده است.",
                        "expired" => "فایل لایسنس منقضی شده است.",
                        "wrong_product" => "این فایل لایسنس برای محصول دیگری است.",
                        "bad_signature" => "فایل لایسنس تغییر کرده یا جعلی است.",
                        _ => "فایل لایسنس نامعتبر است.",
                    };
                    err(400, msg)
                }
            };
        }
        ("POST", "/api/license/check") => {
            let st = match license::load_state() {
                Some(s) => s,
                None => return err(400, "لایسنسی برای بررسی وجود ندارد"),
            };
            return match license::validate(&st.key) {
                Ok(token) => {
                    let seen = st.seen.max(license::now_secs());
                    match license::check_local(&token, seen) {
                        license::LicenseState::Valid(claims) => {
                            let _ = license::save_state(&st.key, &token, seen, license::now_secs());
                            license::set_license_cache(claims.clone(), false);
                            license::clear_degrade();
                            Reply::Json(200, json!({
                                "ok": true,
                                "type": claims.kind,
                                "type_fa": license::kind_to_fa(&claims.kind),
                                "expires_at": claims.exp,
                                "days_left": license::days_until_expiry(&claims),
                            }))
                        }
                        license::LicenseState::NeedsOnlineCheck(claims) => {
                            let _ = license::save_state(&st.key, &token, seen, license::now_secs());
                            license::set_license_cache(claims.clone(), true);
                            license::clear_degrade();
                            Reply::Json(200, json!({ "ok": true, "needs_online": true }))
                        }
                        license::LicenseState::Invalid(r) => {
                            err(400, &format!("توکن نامعتبر: {}", r))
                        }
                    }
                }
                Err(ref e) if e.is_license_error() => {
                    let code = e.code().unwrap_or("unknown");
                    if matches!(code, "license_revoked" | "license_suspended" | "license_expired") {
                        license::clear_state();
                        license::clear_license_cache();
                    }
                    err(403, license::error_code_to_fa(code))
                }
                Err(_) => err(503, "اتصال به سرور لایسنس برقرار نشد."),
            };
        }
        ("GET", "/api/server/config") => {
            return match license::fetch_client_config() {
                Ok(cfg) => Reply::Json(200, cfg),
                Err(e) => err(503, &format!("خطا در دریافت تنظیمات از سرور: {:?}", e)),
            };
        }
        ("GET", "/api/update/status") => {
            return match update::get_staged() {
                Some(s) => Reply::Json(200, json!({
                    "available": true,
                    "version": s.info.version,
                    "mandatory": s.info.mandatory,
                    "notes": s.info.notes,
                })),
                None => Reply::Json(200, json!({ "available": false })),
            };
        }
        _ => {}
    }

    // ---- از اینجا به بعد احراز هویت لازم است
    let (user, role) = {
        let mut s = lk(&app.sessions);
        match s.get_mut(token) {
            Some(x) if x.exp > Instant::now() => {
                x.exp = Instant::now() + SESSION_TTL;
                (x.user.clone(), x.role.clone())
            }
            _ => return err(401, "نشست پایان یافته؛ دوباره وارد شوید"),
        }
    };
    let admin = role == "admin";

    match (method, path) {
        ("GET", "/api/me") => Reply::Json(200, json!({ "u": user, "r": role })),
        ("POST", "/api/logout") => {
            lk(&app.sessions).remove(token);
            Reply::Json(200, json!({}))
        }
        ("POST", "/api/query") => {
            let sql = bj["sql"].as_str().unwrap_or("");
            let params: Vec<J> = bj["params"].as_array().cloned().unwrap_or_default();
            let max = bj["max"]
                .as_u64()
                .map(|m| m as usize)
                .unwrap_or(DEFAULT_MAX_ROWS)
                .min(HARD_MAX_ROWS);
            match run_query(&read_conn(app), sql, &params, max) {
                Ok(v) => Reply::Json(200, v),
                Err(m) => err(400, &m),
            }
        }
        // ورود داده از اکسل: فقط خواندن فایل و برگرداندن سطرها؛ درج از مسیر /api/tx انجام می‌شود
        ("POST", "/api/xlsx") => match parse_xlsx(body) {
            Ok((head, rows)) => Reply::Json(200, json!({ "head": head, "rows": rows })),
            Err(m) => err(400, &m),
        },
        ("POST", "/api/calc_invoice") => match accounting::calc_invoice_json(&bj) {
            Ok(v) => Reply::Json(200, v),
            Err(m) => err(400, &m),
        },
        ("POST", "/api/validate_payment") => match accounting::validate_payment_json(&bj) {
            Ok(v) => Reply::Json(200, v),
            Err(m) => err(400, &m),
        },
        ("POST", "/api/validate_cheque") => match accounting::validate_cheque_json(&bj) {
            Ok(v) => Reply::Json(200, v),
            Err(m) => err(400, &m),
        },
        ("POST", "/api/tx") => {
            if license::is_degraded() {
                return err(403, "برنامه در حالت فقط‌خواندنی است؛ لطفاً لایسنس را بررسی و فعال کنید");
            }
            let ops: Vec<J> = bj["ops"].as_array().cloned().unwrap_or_default();
            let scope = bj["scope"].as_str().unwrap_or("");
            match run_tx(&mut lk(&app.db), &ops, &user, &role, scope) {
                Ok(ids) => Reply::Json(200, json!({ "ids": ids })),
                Err(m) => err(400, &m),
            }
        }
        ("POST", "/api/pass") => {
            let (o, n) = (
                bj["o"].as_str().unwrap_or(""),
                bj["n"].as_str().unwrap_or(""),
            );
            if n.chars().count() < 6 {
                return err(400, "رمز تازه کوتاه است");
            }
            let a = lk(&app.auth);
            let cur: Option<(String, String)> = a
                .query_row("SELECT salt,hash FROM users WHERE u=?1", [&user], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .ok();
            match cur {
                Some((s, h)) if same(&hash_pw(o, &s), &h) => {
                    let salt = rand_hex(12);
                    let nh = hash_pw(n, &salt);
                    let _ = a.execute(
                        "UPDATE users SET salt=?1,hash=?2 WHERE u=?3",
                        rusqlite::params![salt, nh, user],
                    );
                    Reply::Json(200, json!({}))
                }
                _ => err(401, "رمز فعلی اشتباه است"),
            }
        }
        ("GET", "/api/users") if admin => {
            let a = lk(&app.auth);
            let mut out = Vec::new();
            if let Ok(mut st) =
                a.prepare("SELECT u,role,COALESCE(name,u),created FROM users ORDER BY created")
            {
                if let Ok(mut rows) = st.query([]) {
                    while let Ok(Some(r)) = rows.next() {
                        out.push(json!({ "u": r.get::<_, String>(0).unwrap_or_default(), "r": r.get::<_, String>(1).unwrap_or_default(),
                                         "name": r.get::<_, String>(2).unwrap_or_default(), "at": r.get::<_, String>(3).unwrap_or_default() }));
                    }
                }
            }
            Reply::Json(200, json!({ "v": out }))
        }
        ("POST", "/api/users") if admin => {
            let u = bj["u"].as_str().unwrap_or("");
            let a = lk(&app.auth);
            if bj["del"].as_bool().unwrap_or(false) {
                if u == user {
                    return err(400, "حذف حساب خود ممکن نیست");
                }
                let _ = a.execute("DELETE FROM users WHERE u=?1", [u]);
                lk(&app.sessions).retain(|_, s| s.user != u);
                return Reply::Json(200, json!({}));
            }
            let p = bj["p"].as_str().unwrap_or("");
            let r = bj["r"].as_str().unwrap_or("");
            if !valid_user(u)
                || p.chars().count() < 6
                || !["admin", "accountant", "warehouse"].contains(&r)
            {
                return err(400, "اطلاعات کاربر نامعتبر است");
            }
            let salt = rand_hex(12);
            let h = hash_pw(p, &salt);
            let nm = bj["name"].as_str().unwrap_or(u);
            let res = if bj["reset"].as_bool().unwrap_or(false) {
                a.execute(
                    "UPDATE users SET salt=?1,hash=?2,role=?3,name=?4 WHERE u=?5",
                    rusqlite::params![salt, h, r, nm, u],
                )
            } else {
                a.execute(
                    "INSERT INTO users(u,salt,hash,role,name) VALUES (?1,?2,?3,?4,?5)",
                    rusqlite::params![u, salt, h, r, nm],
                )
            };
            match res {
                Ok(_) => Reply::Json(200, json!({})),
                Err(e) => err(400, &emsg(&e)),
            }
        }
        ("GET", "/api/backup") if admin => {
            let tmp = app.dir.join(format!("export-{}.tmp", rand_hex(6)));
            // VACUUM INTO یک دستور نوشتن است و روی اتصال query_only کار نمی‌کند؛
            // از یک اتصال تازه‌ی فقط-خواندنی (بدون PRAGMA query_only) استفاده می‌شود.
            let dbp = app.dir.join("hesab.db");
            let r = match Connection::open_with_flags(&dbp, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                Ok(rc) => backup_to(&rc, &tmp),
                Err(e) => Err(emsg(&e)),
            };
            if let Err(m) = r {
                let _ = fs::remove_file(&tmp);
                return err(500, &m);
            }
            let bytes = fs::read(&tmp).unwrap_or_default();
            let _ = fs::remove_file(&tmp);
            let name: String = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("backup")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            Reply::Bytes(
                bytes,
                "application/octet-stream",
                Some(format!("attachment; filename=\"hesabyar-{}.db\"", name)),
            )
        }
        ("POST", "/api/restore") if admin => match restore_db(app, body) {
            Ok(_) => Reply::Json(200, json!({})),
            Err(m) => err(400, &m),
        },
        // پشتیبان‌گیری به سبک payman: فایل‌های نام‌گذاری‌شده در پوشه‌ی قابل تنظیم
        ("GET", "/api/backup_list") if admin => {
            let dir = app.dir.join("Backups");
            let mut files = vec![];
            if let Ok(rd) = fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if (n.starts_with("hesabyar-") || n.starts_with("auto-")) && n.ends_with(".db") {
                        let meta = e.metadata().ok();
                        let mtime = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                        files.push(json!({"name": n, "auto": n.starts_with("auto-"), "mtime": mtime, "path": e.path().to_string_lossy(), "size": meta.map(|m| m.len()).unwrap_or(0)}));
                    }
                }
            }
            files.sort_by(|a, b| b["mtime"].as_u64().cmp(&a["mtime"].as_u64()).then_with(|| b["name"].as_str().cmp(&a["name"].as_str())));
            Reply::Json(200, json!({"dir": dir.to_string_lossy(), "files": files}))
        }
        ("POST", "/api/backup_now") if admin => {
            let dir = app.dir.join("Backups");
            if let Err(m) = fs::create_dir_all(&dir) { return err(500, &m.to_string()); }
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let name = format!("hesabyar-{}-{}.db", secs, rand_hex(2));
            let path = dir.join(&name);
            let dbp = app.dir.join("hesab.db");
            match Connection::open_with_flags(&dbp, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| emsg(&e))
                .and_then(|rc| backup_to(&rc, &path).map(|_| rc)) {
                Err(m) => err(500, &m),
                Ok(rc) => {
                    mirror_backup_file(&rc, &app.dir, &path);
                    // نگه‌داری ۱۴ نسخه‌ی آخر
                    let keep = bj["keep"].as_u64().unwrap_or(14).max(1) as usize;
                    let mut all: Vec<PathBuf> = fs::read_dir(&dir).ok().map(|rd| rd.flatten().map(|e| e.path())
                        .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("hesabyar-")).unwrap_or(false)).collect()).unwrap_or_default();
                    all.sort();
                    while all.len() > keep { let _ = fs::remove_file(all.remove(0)); }
                    Reply::Json(200, json!({"path": path.to_string_lossy(), "name": name}))
                }
            }
        }
        ("POST", "/api/restore_path") if admin => {
            let src = bj["path"].as_str().unwrap_or("");
            let bdir = match fs::canonicalize(app.dir.join("Backups")) {
                Ok(p) => p,
                Err(_) => return err(400, "پوشه پشتیبان یافت نشد"),
            };
            let src_path = match fs::canonicalize(src) {
                Ok(p) => p,
                Err(_) => return err(400, "فایل پشتیبان پیدا نشد"),
            };
            let ext_ok = src_path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("db")).unwrap_or(false);
            if !src_path.starts_with(&bdir) || !ext_ok {
                return err(403, "مسیر فایل پشتیبان مجاز نیست");
            }
            let bytes = match fs::read(&src_path) { Ok(b) => b, Err(_) => return err(400, "فایل پشتیبان پیدا نشد") };
            match restore_db(app, &bytes) {
                Ok(_) => Reply::Json(200, json!({})),
                Err(m) => err(400, &m),
            }
        },
        ("POST", "/api/maint") if admin => {
            let act = bj["action"].as_str().unwrap_or("");
            match maint(&mut lk(&app.db), act) {
                Ok(v) => Reply::Json(200, v),
                Err(m) => err(400, &m),
            }
        }
        // خاموشی تمیز (برای اجرای سرویس/اسکریپت): checkpoint و خروج
        ("POST", "/api/shutdown") if admin => {
            let _ = lk(&app.db).execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);");
            log(&app.dir, &format!("shutdown by {}", user));
            if let Some(m) = update::apply_on_exit() {
                log(&app.dir, &format!("update: {}", m));
            }
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                std::process::exit(0);
            });
            Reply::Json(200, json!({ "ok": true }))
        }
        // =========================================================
        // لایسنس — مسیرهای عمومی (بدون نیاز به session app)
        // =========================================================

        // غیرفعال‌سازی روی این دستگاه
        ("POST", "/api/license/deactivate") if admin => {
            let st = match license::load_state() {
                Some(s) => s,
                None => return err(400, "لایسنسی برای غیرفعال‌سازی وجود ندارد"),
            };
            match license::deactivate(&st.key) {
                Ok(_) | Err(license::ApiError::License { .. }) => {
                    license::clear_state();
                    license::clear_license_cache();
                    Reply::Json(200, json!({ "ok": true }))
                }
                Err(_) => err(503, "اتصال به سرور ممکن نبود. بعداً تلاش کنید."),
            }
        }

        // نصب آپدیت
        ("POST", "/api/update/install") if admin => {
            match update::get_staged() {
                Some(_) => {
                    let d = app.dir.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(500));
                        if let Some(m) = update::apply_on_exit() {
                            log(&d, &format!("update install: {}", m));
                        }
                        std::process::exit(0);
                    });
                    Reply::Json(200, json!({ "ok": true }))
                }
                None => err(404, "آپدیتی برای نصب آماده نیست"),
            }
        }

        (_, p) if p.starts_with("/api/") => err(403, "دسترسی ندارید"),
        _ => err(404, "یافت نشد"),
    }
}

fn mask_key(key: &str) -> String {
    if key.len() <= 4 {
        return "****".to_string();
    }
    format!("****-{}", &key[key.len() - 4..])
}

// ------------------------------------------------------------ HTTP
fn hdr(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn respond(rq: Request, rep: Reply) {
    let sec = [
        hdr("X-Content-Type-Options", "nosniff"),
        hdr("X-Frame-Options", "DENY"),
        hdr("Referrer-Policy", "no-referrer"),
        hdr("Cache-Control", "no-store"),
    ];
    let resp: Response<Cursor<Vec<u8>>> = match rep {
        Reply::Json(code, v) => Response::from_data(v.to_string().into_bytes())
            .with_status_code(code)
            .with_header(hdr("Content-Type", "application/json; charset=utf-8")),
        Reply::Bytes(b, ct, disp) => {
            let mut r = Response::from_data(b).with_header(hdr("Content-Type", ct));
            if let Some(d) = disp {
                r = r.with_header(hdr("Content-Disposition", &d));
            }
            r
        }
        Reply::NoContent => Response::from_data(Vec::new()).with_status_code(204),
    };
    let mut resp = resp;
    for h in sec {
        resp = resp.with_header(h);
    }
    let _ = rq.respond(resp);
}

fn handle(app: Arc<App>, mut rq: Request, port: u16) {
    let url = rq.url().to_string();
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (url.clone(), String::new()),
    };
    let method = rq.method().clone();
    let mut host_ok = false;
    let mut origin_ok = true;
    let mut token = String::new();
    for h in rq.headers() {
        if h.field.equiv("Host") {
            let v = h.value.as_str();
            host_ok = v == format!("127.0.0.1:{}", port) || v == format!("localhost:{}", port);
        } else if h.field.equiv("Origin") {
            let v = h.value.as_str();
            origin_ok = v == format!("http://127.0.0.1:{}", port) || v == format!("http://localhost:{}", port);
        } else if h.field.equiv("Authorization") {
            token = h.value.as_str().strip_prefix("Bearer ").unwrap_or("").to_string();
        }
    }
    if !host_ok {
        return respond(rq, err(403, "Host نامعتبر"));
    }
    if method == Method::Post && !origin_ok {
        return respond(rq, err(403, "Origin نامعتبر"));
    }
    if method == Method::Get && !path.starts_with("/api/") {
        let resp = match path.as_str() {
            "/" | "/index.html" => Response::from_data(INDEX_HTML.as_bytes().to_vec())
                .with_header(hdr("Content-Type", "text/html; charset=utf-8"))
                .with_header(hdr("Cache-Control", "no-cache"))
                .with_header(hdr("X-Content-Type-Options", "nosniff"))
                .with_header(hdr("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'")),
            "/font.woff2" => Response::from_data(FONT.to_vec())
                .with_header(hdr("Content-Type", "font/woff2"))
                .with_header(hdr("Cache-Control", "public, max-age=31536000, immutable")),
            _ => Response::from_data(b"404".to_vec()).with_status_code(404),
        };
        let _ = rq.respond(resp);
        return;
    }
    let limit = if path == "/api/restore" {
        MAX_RESTORE
    } else {
        MAX_JSON
    };
    let mut body = Vec::new();
    if method == Method::Post {
        if rq.as_reader().take(limit).read_to_end(&mut body).is_err() {
            return respond(rq, err(400, "خواندن درخواست ناموفق بود"));
        }
    }
    let rep = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        dispatch(&app, method.as_str(), &path, &query, &token, &body)
    }))
    .unwrap_or_else(|_| {
        log(&app.dir, &format!("panic in {}", path));
        err(500, "خطای داخلی برنامه")
    });
    respond(rq, rep);
}

// ------------------------------------------------------------ اجرای پنجره‌ی برنامه
fn open_ui(url: &str) {

    #[cfg(windows)]
    {
        let mut cands: Vec<PathBuf> = Vec::new();
        for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            if let Ok(b) = std::env::var(var) {
                cands.push(Path::new(&b).join(r"Microsoft\Edge\Application\msedge.exe"));
                cands.push(Path::new(&b).join(r"Google\Chrome\Application\chrome.exe"));
            }
        }
        for exe in cands {
            if exe.exists() {
                let ok = Command::new(&exe)
                    .arg(format!("--app={}", url))
                    .arg("--window-size=1440,880")
                    .arg("--no-first-run")
                    .spawn()
                    .is_ok();
                if ok {
                    return;
                }
            }
        }
        use std::os::windows::process::CommandExt;
        let _ = Command::new("cmd")
            .creation_flags(0x0800_0000)
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// آیا سروری از قبل روی پورت برنامه گوش می‌دهد؟ (نمونه‌ی در حال اجرا)
pub fn port_open() -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port())),
        Duration::from_millis(400),
    )
    .is_ok()
}

/// گزینه‌های چرخه‌ی عمر و نگه‌داری — نقطه‌ی توسعه برای حالت‌های اجرای مختلف.
///
/// * `browser`  : نسخه‌ی قابل‌حمل؛ رابط در Edge/Chrome و با بستن پنجره (قطع ضربان) خارج می‌شود.
/// * `embedded` : پنجره‌ی بومی Tauri؛ چرخه‌ی عمر را Tauri مدیریت می‌کند و خودکار بسته نمی‌شود.
/// * `server`   : اجرای بدون پنجره و بدون خروج خودکار؛ برای اجرای طولانی‌مدت/سرویس.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// باز کردن رابط کاربری در مرورگر سیستم
    pub open_window: bool,
    /// خروج خودکار پس از این مدت بی‌ضربانی از رابط؛ `None` = هرگز خارج نشو
    pub idle_exit: Option<Duration>,
    /// نگه‌داری دوره‌ای: checkpoint، بهینه‌سازی، پاک‌سازی نشست‌ها و پشتیبان روزانه
    pub maintenance: bool,
}

impl Options {
    pub const fn browser() -> Self {
        Self { open_window: true, idle_exit: Some(Duration::from_secs(180)), maintenance: true }
    }
    pub const fn embedded() -> Self {
        Self { open_window: false, idle_exit: None, maintenance: true }
    }
    pub const fn server() -> Self {
        Self { open_window: false, idle_exit: None, maintenance: true }
    }
    pub const fn with_idle_exit(mut self, d: Option<Duration>) -> Self {
        self.idle_exit = d;
        self
    }
    /// اعمال متغیرهای محیطی:
    /// `HESABYAR_NO_EXIT=1` → هرگز خودکار خارج نشو؛
    /// `HESABYAR_IDLE_EXIT_MIN=<دقیقه>` → مهلت بی‌ضربانی (۰ = هرگز).
    pub fn from_env(mut self) -> Self {
        if let Ok(v) = std::env::var("HESABYAR_NO_EXIT") {
            let v = v.trim().to_ascii_lowercase();
            if v == "1" || v == "true" || v == "yes" {
                self.idle_exit = None;
            }
        }
        if let Ok(v) = std::env::var("HESABYAR_IDLE_EXIT_MIN") {
            if let Ok(m) = v.trim().parse::<u64>() {
                self.idle_exit = if m == 0 { None } else { Some(Duration::from_secs(m * 60)) };
            }
        }
        self
    }
}

/// نگه‌داری دوره‌ای برای اجرای طولانی‌مدت: نشست‌های منقضی، WAL و آمار را مرتب نگه می‌دارد
/// و پشتیبان روزانه را حتی اگر برنامه روزها باز بماند، انجام می‌دهد.
fn spawn_maintenance(app: Arc<App>, dir: PathBuf, db_path: PathBuf) {
    std::thread::spawn(move || {
        let mut tick: u64 = 0;
        loop {
            std::thread::sleep(Duration::from_secs(60));
            tick += 1;
            if tick % 15 == 0 {
                let _ = lk(&app.db).execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
                let now = Instant::now();
                lk(&app.sessions).retain(|_, s| s.exp > now);
                lk(&app.fails).retain(|_, (_, t)| t.elapsed() < Duration::from_secs(3600));
                auto_backup(&dir, &db_path);
            }
            if tick % 360 == 0 {
                let _ = lk(&app.db).execute_batch("PRAGMA optimize;");
            }
        }
    });
}

/// نسخه‌ی کوتاه `run_with`؛ `open_window=true` = حالت مرورگر، `false` = حالت جاسازی‌شده.
pub fn run(open_window: bool) {
    run_with(if open_window { Options::browser() } else { Options::embedded() })
}

/// اجرای کامل برنامه با گزینه‌های دلخواه. تا زمانی که سرور زنده است بلوکه می‌ماند
/// (مگر آنکه پورت اشغال یا پایگاه‌داده معیوب باشد که بی‌درنگ برمی‌گردد).


/* ===================== مهاجرت نسخه‌ی برنامه (auto-upgrade) ===================== */
fn ver_tuple(v: &str) -> (u32, u32, u32) {
    let mut it = v.trim().trim_start_matches(['v','V']).split('.');
    let a = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let b = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let c = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    (a, b, c)
}
fn ver_ge(a: (u32,u32,u32), b: (u32,u32,u32)) -> bool { a >= b }

/// بررسی نسخه‌ی ذخیره‌شده و اعمال مهاجرت‌های لازم. خروجی: شرح کارهای انجام‌شده.
pub fn app_migrate(c: &Connection) -> Result<Vec<String>, String> {
    let cur = env!("CARGO_PKG_VERSION");
    let old: String = c.query_row("SELECT value FROM settings WHERE key='app_version'", [], |r| r.get(0))
        .unwrap_or_else(|_| String::new());
    let mut done = Vec::new();
    if old.is_empty() {
        done.push(format!("نصب اولیه — نسخه {}", cur));
    } else {
        let o = ver_tuple(&old);
        let n = ver_tuple(cur);
        if o == n { return Ok(done); }
        done.push(format!("ارتقا {} → {}", old, cur));
        // ---- مهاجرت ۴.۱۵ → ۴.۱۸: ارتقای ایمن روش ارزش‌گذاری به FIFO ----
        if !ver_ge(o, (4,18,0)) {
            let prev_m: String = c.query_row("SELECT value FROM settings WHERE key='costing_method'", [], |r| r.get(0))
                .unwrap_or_else(|_| "weighted_avg".into());
            if prev_m != "fifo" {
                c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('fifo_prev_method',?1)", rusqlite::params![prev_m])
                    .map_err(|e| e.to_string())?;
                c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('costing_method','fifo')", [])
                    .map_err(|e| e.to_string())?;
                c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('fifo_migrated_at',datetime('now','localtime'))", [])
                    .map_err(|e| e.to_string())?;
                // هم‌ترازی ایمن stock_bal با stock_moves بدون دستکاری اسناد ثبت‌شده قبلی
                let drift: i64 = c.query_row(
                    "SELECT COUNT(*) FROM (SELECT product_id,warehouse_id,SUM(qty) q,SUM(value) v FROM (SELECT product_id,warehouse_id,qty,value FROM stock_moves UNION ALL SELECT product_id,warehouse_id,-qty,-value FROM stock_bal) GROUP BY product_id,warehouse_id HAVING ABS(q)>0.000001 OR v<>0)",
                    [], |r| r.get(0),
                ).unwrap_or(0);
                if drift > 0 {
                    c.execute_batch(
                        "DELETE FROM stock_bal;
                         INSERT INTO stock_bal(product_id,warehouse_id,qty,value)
                         SELECT product_id,warehouse_id,SUM(qty),SUM(value) FROM stock_moves
                         GROUP BY product_id,warehouse_id
                         HAVING ABS(SUM(qty))>0.000001 OR SUM(value)<>0;"
                    ).map_err(|e| e.to_string())?;
                    done.push(format!("هم‌ترازی موجودی {} ردیف کالا/انبار پیش از فعال‌سازی FIFO انجام شد", drift));
                }
                c.execute(
                    "INSERT INTO audit_log(user,action,detail) VALUES('system','migrate_fifo',?1)",
                    rusqlite::params![format!("ارتقای روش ارزش‌گذاری موجودی از {} به FIFO (نسخه {}) — اسناد ثبت‌شده قبلی دستکاری نشدند", prev_m, cur)],
                ).map_err(|e| e.to_string())?;
                done.push("روش ارزش‌گذاری موجودی به FIFO (اولین صادره از اولین وارده) ارتقا یافت".into());
            }
        }
        // ---- مهاجرت ۳.x → ۴.x: تنظیمات جدید معماری IPC ----
        if !ver_ge(o, (4,0,0)) {
            let defaults: &[(&str,&str)] = &[
                ("payroll_mode","monthly"), ("backup_keep","14"), ("auto_backup","1"),
                ("invoice_template",""), ("ins_template",""), ("biz_type","trade")
            ];
            for (k,v) in defaults {
                c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,?2)", rusqlite::params![k,v])
                    .map_err(|e| e.to_string())?;
            }
            done.push("تنظیمات نسخه ۴ اضافه شد".into());
        }
        // ---- مهاجرت ۲.x → ۳.x ----
        if !ver_ge(o, (3,0,0)) {
            c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES('invoice_note','')", [])
                .map_err(|e| e.to_string())?;
            done.push("تنظیمات نسخه ۳ اضافه شد".into());
        }
    }
    // اطمینان از وجود حساب‌های生产 (خود‌ترمیمی: رفع ارور «کدینگ 1306 یافت نشد»)
    let mfg: &[(&str,&str)] = &[
        ("1303","سرمایه در جریان تولید (کالای در جریان ساخت)"),
        ("1304","موجودی محصولات تولیدی"),
        ("1305","موجودی بسته‌بندی"),
        ("1306","موجودی مواد اولیه"),
        ("8112","هزینه مواد مستقیم مصرفی"),
        ("8113","هزینه حقوق و دستمزد مستقیم"),
        ("8114","هزینه‌های سربار ساخت (جذب‌شده)"),
        ("8115","هزینه استهلاک تولید"),
    ];
    let p13: Option<i64> = c.query_row("SELECT id FROM accounts WHERE code='13' AND level=2", [], |r| r.get(0)).ok();
    let p81: Option<i64> = c.query_row("SELECT id FROM accounts WHERE code='81' AND level=2", [], |r| r.get(0)).ok();
    for (code,name) in mfg {
        let parent = if code.starts_with("13") { p13 } else { p81 };
        c.execute("INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,parent_id,stmt,is_system) VALUES(?1,?2,3,'D',?3,?4,0,1)",
            rusqlite::params![code, name, if code.starts_with("13") {"asset"} else {"expense"}, parent])
            .map_err(|e| e.to_string())?;
        c.execute("UPDATE accounts SET active=1 WHERE code=?1", rusqlite::params![code]).map_err(|e| e.to_string())?;
    }
    // خودترمیمی نام‌های حساب‌هایی که با متن \u200c ذخیره شده‌اند (نسخه‌های قبل)
    let name_fixes: &[(&str,&str)] = &[
        ("8116","هزینه‌های جذب‌نشده سربار ساخت"),
        ("8117","هزینه ملزومات و مواد مصرفی"),
        ("8118","هزینه سوخت و آب و برق و گاز کارخانه"),
        ("8119","تعمیر و نگهداری ماشین‌آلات و تجهیزات تولید"),
        ("8120","هزینه مواد مصرفی غیرمستقیم تولید"),
        ("8121","هزینه حمل بار به کارخانه"),
        ("8122","سایر هزینه‌های سربار ساخت"),
        ("8123","هزینه سفر، اقامت و ماموریت"),
        ("8124","هزینه پذیرایی و آبدارخانه"),
        ("8125","هزینه آموزش کارکنان"),
        ("8126","حق‌الزحمه، حق‌الوکاله و مشاوره"),
        ("8127","تبلیغات، بازاریابی و پورسانت فروش"),
        ("8128","هزینه بسته‌بندی و انبارداری فروش"),
        ("8129","هزینه مطالبات سوخت‌شده و مشکوک‌الوصول"),
        ("8130","سایر هزینه‌های عملیاتی"),
        ("1307","موجودی ملزومات و مواد مصرفی"),
    ];
    for (code, name) in name_fixes {
        c.execute("UPDATE accounts SET name=?1 WHERE code=?2 AND (name LIKE ?3 OR name<>?1)",
                  rusqlite::params![name, code, "%200c%"])
            .map_err(|e| e.to_string())?;
    }
    // اطمینان از وجود ایندکس‌های سرعت بالا (Schema 9 — خودترمیمی برای دیتابیس‌های قدیمی)
    c.execute_batch(SCHEMA9).map_err(|e| e.to_string())?;
    // اطمینان از ثبت روش محاسبه FIFO در نصب‌های تازه
    c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES('costing_method','fifo')", [])
        .map_err(|e| e.to_string())?;
    c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('app_version',?1)", rusqlite::params![cur])
        .map_err(|e| e.to_string())?;
    Ok(done)
}

/// ساخت هسته (DB، اتصال‌ها، مهاجرت، نگهداری) بدون سرور HTTP — برای IPC
pub fn init_core(opts: &Options) -> Option<Arc<App>> {
    let dir = data_dir();
    let db_path = dir.join("hesab.db");
    let mut w = match open_data(&db_path, false) {
        Ok(c) => c,
        Err(e) => { log(&dir, &format!("open db: {}", e)); return None; }
    };
    if let Err(e) = migrate(&mut w) {
        log(&dir, &format!("migrate: {}", e));
        return None;
    }
    // مهاجرت-self نسخه‌ی برنامه (قدیم → جدید)
    match app_migrate(&w) {
        Ok(steps) => for st in steps { log(&dir, &format!("app migrate: {}", st)); },
        Err(e) => log(&dir, &format!("app migrate error: {}", e)),
    }
    let auth = match open_auth(&dir.join("auth.db")) {
        Ok(c) => c,
        Err(e) => { log(&dir, &format!("open auth db: {}", e)); return None; }
    };
    let mut rdb = Vec::with_capacity(RD_CONNS);
    for _ in 0..RD_CONNS {
        match open_data(&db_path, true) {
            Ok(c) => rdb.push(Mutex::new(c)),
            Err(e) => { log(&dir, &format!("read conn: {}", e)); return None; }
        }
    }
    let app = Arc::new(App {
        db: Mutex::new(w),
        rdb,
        rnext: AtomicUsize::new(0),
        auth: Mutex::new(auth),
        sessions: Mutex::new(HashMap::new()),
        fails: Mutex::new(HashMap::new()),
        last_ping: Mutex::new(None),
        dir: dir.clone(),
    });
    {
        let (d, pth) = (dir.clone(), db_path.clone());
        std::thread::spawn(move || auto_backup(&d, &pth));
    }
    if opts.maintenance {
        spawn_maintenance(app.clone(), dir.clone(), db_path.clone());
    }
    Some(app)
}

pub fn run_with(opts: Options) {
    let opts = opts.from_env();
    let p = port();
    let url = format!("http://127.0.0.1:{}/", p);
    // نمونه‌ی دوم: فقط پنجره را باز می‌کند
    let server = match Server::http(format!("127.0.0.1:{}", p)) {
        Ok(s) => s,
        Err(_) => {
            if opts.open_window {
                open_ui(&url);
            }
            return;
        }
    };
    let dir = data_dir();
    let db_path = dir.join("hesab.db");
    let mut w = match open_data(&db_path, false) {
        Ok(c) => c,
        Err(e) => {
            log(&dir, &format!("open db: {}", e));
            return;
        }
    };
    if let Err(e) = migrate(&mut w) {
        log(&dir, &format!("migrate: {}", e));
        return;
    }
    match app_migrate(&w) {
        Ok(steps) => for st in steps { log(&dir, &format!("app migrate: {}", st)); },
        Err(e) => log(&dir, &format!("app migrate error: {}", e)),
    }
    let auth = match open_auth(&dir.join("auth.db")) {
        Ok(c) => c,
        Err(e) => {
            log(&dir, &format!("open auth db: {}", e));
            return;
        }
    };
    let mut rdb = Vec::with_capacity(RD_CONNS);
    for _ in 0..RD_CONNS {
        match open_data(&db_path, true) {
            Ok(c) => rdb.push(Mutex::new(c)),
            Err(e) => {
                log(&dir, &format!("read conn: {}", e));
                return;
            }
        }
    }
    let app = Arc::new(App {
        db: Mutex::new(w),
        rdb,
        rnext: AtomicUsize::new(0),
        auth: Mutex::new(auth),
        sessions: Mutex::new(HashMap::new()),
        fails: Mutex::new(HashMap::new()),
        last_ping: Mutex::new(None),
        dir: dir.clone(),
    });

    {
        let (d, pth) = (dir.clone(), db_path.clone());
        std::thread::spawn(move || auto_backup(&d, &pth));
    }
    if opts.maintenance {
        spawn_maintenance(app.clone(), dir.clone(), db_path.clone());
    }
    // خروج خودکار فقط اگر مهلت بی‌ضربانی تعیین شده باشد (حالت مرورگر)
    if let Some(idle) = opts.idle_exit {
        let a = app.clone();
        let started = Instant::now();
        let grace = Duration::from_secs(120);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(10));
            let lp = *lk(&a.last_ping);
            let dead = match lp {
                Some(t) => t.elapsed() > idle,
                None => started.elapsed() > idle.min(grace),
            };
            if dead {
                let _ = lk(&a.db).execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);");
                if let Some(m) = update::apply_on_exit() {
                    log(&a.dir, &format!("update: {}", m));
                }
                log(&a.dir, "idle exit");
                std::process::exit(0);
            }
        });
    }
    if opts.open_window {
        open_ui(&url);
    }
    // ---- بررسی لایسنس در استارت (بدون block کردن UI) ----
    {
        let d = dir.clone();
        std::thread::spawn(move || {
            // بارگذاری آپدیت staged از جلسه‌ی قبل
            update::load_staged(&d);
            // بررسی لایسنس محلی
            if let Some(st) = license::load_state() {
                let seen = st.seen.max(license::now_secs());
                // بالاترین seen را به‌روز کن و ذخیره کن
                let new_seen = seen;
                match license::check_local(&st.token, seen) {
                    license::LicenseState::Valid(claims) => {
                        let _ = license::save_state(&st.key, &st.token, new_seen, st.last_online);
                        license::set_license_cache(claims.clone(), false);
                        log(&d, &format!("license: valid ({})", license::kind_to_fa(&claims.kind)));
                        // تله‌متری استارت
                        license::send_telemetry_event("app_start", serde_json::Value::Null, Some(&st.key));
                    }
                    license::LicenseState::NeedsOnlineCheck(claims) => {
                        license::set_license_cache(claims.clone(), true);
                        log(&d, "license: needs online check — trying validate");
                        // تلاش آنلاین
                        match license::validate(&st.key) {
                            Ok(new_token) => {
                                let s2 = license::now_secs();
                                match license::check_local(&new_token, s2) {
                                    license::LicenseState::Valid(c2) | license::LicenseState::NeedsOnlineCheck(c2) => {
                                        let needs2 = matches!(license::check_local(&new_token, s2), license::LicenseState::NeedsOnlineCheck(_));
                                        let _ = license::save_state(&st.key, &new_token, s2, s2);
                                        license::set_license_cache(c2, needs2);
                                        log(&d, "license: validated online OK");
                                    }
                                    license::LicenseState::Invalid(r) => {
                                        log(&d, &format!("license: online token invalid: {}", r));
                                        license::schedule_degrade();
                                    }
                                }
                            }
                            Err(ref e) if e.is_license_error() => {
                                let code = e.code().unwrap_or("unknown");
                                log(&d, &format!("license: server error: {}", code));
                                if matches!(code, "license_revoked" | "license_suspended" | "license_expired") {
                                    license::clear_state();
                                    license::clear_license_cache();
                                } else {
                                    // خطاهای دیگر: نگه‌داری محلی + حالت محدود
                                    license::schedule_degrade();
                                }
                            }
                            Err(_) => {
                                // شبکه قطع → نگه‌داری محلی (پنجره‌ی رواداری آفلاین)
                                log(&d, "license: network unavailable, using local token");
                            }
                        }
                        license::send_telemetry_event("app_start", serde_json::Value::Null, Some(&st.key));
                    }
                    license::LicenseState::Invalid(reason) => {
                        log(&d, &format!("license: local check failed: {}", reason));
                        license::clear_license_cache();
                        // تأخیر تخریب (نه قفل فوری)
                        license::schedule_degrade();
                    }
                }
            } else {
                log(&d, "license: no stored state — activation required");
                license::send_telemetry_event("app_start", serde_json::Value::Null, None);
            }
        });
    }
    // ---- بررسی به‌روزرسانی: یک بار در هر اجرا، در پس‌زمینه ----
    {
        let d = dir.clone();
        let key = license::load_state().map(|s| s.key).unwrap_or_default();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            let msg = update::check_and_stage(&d, &key);
            log(&d, &format!("update: {}", msg));
            // بررسی دوره‌ای هر ۲۴ ساعت در حین اجرا
            loop {
                std::thread::sleep(Duration::from_secs(3600));
                if update::should_check(&d) {
                    let cur_key = license::load_state().map(|s| s.key).unwrap_or_default();
                    let m = update::check_and_stage(&d, &cur_key);
                    log(&d, &format!("update periodic: {}", m));
                }
            }
        });
    }
    // ---- تأیید دوره‌ای لایسنس (هر ۲۴ ساعت در حین اجرا) ----
    {
        let d = dir.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(86_400));
                if let Some(st) = license::load_state() {
                    match license::validate(&st.key) {
                        Ok(new_token) => {
                            let s = license::now_secs();
                            if let license::LicenseState::Valid(c) | license::LicenseState::NeedsOnlineCheck(c) =
                                license::check_local(&new_token, s)
                            {
                                let needs = matches!(license::check_local(&new_token, s), license::LicenseState::NeedsOnlineCheck(_));
                                let _ = license::save_state(&st.key, &new_token, s, s);
                                license::set_license_cache(c, needs);
                                log(&d, "license: periodic validate OK");
                            }
                        }
                        Err(ref e) if e.is_license_error() => {
                            let code = e.code().unwrap_or("unknown");
                            if matches!(code, "license_revoked" | "license_suspended" | "license_expired") {
                                license::clear_state();
                                license::clear_license_cache();
                                log(&d, &format!("license: periodic — revoked/suspended/expired: {}", code));
                            }
                        }
                        Err(_) => {}
                    }
                }
            }
        });
    }
    log(
        &dir,
        &format!(
            "listen 127.0.0.1:{} window={} idle_exit={}",
            p,
            opts.open_window,
            opts.idle_exit.map(|d| format!("{}s", d.as_secs())).unwrap_or_else(|| "never".into())
        ),
    );
    for rq in server.incoming_requests() {
        let a = app.clone();
        std::thread::spawn(move || handle(a, rq, p));
    }
}


/* ==============================l repetitive لایه IPC ============= */
/// پوششِ قابل‌اشتراکِ هسته برای نگه‌داری در Tauri State
#[derive(Clone)]
pub struct Core(pub Arc<App>);

impl Core {
    /// اجرای یک فراخوانی API دقیقاً مثل مسیر HTTP، ولی بدون شبکه
    pub fn call(&self, method: &str, path: &str, token: &str, body: &[u8]) -> (u16, J) {
        let rep = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch(&self.0, method, path, "", token, body)
        })).unwrap_or_else(|_| err(500, "خطای داخلی برنامه"));
        rep.into_json()
    }
    /// نسخه‌ی باینری (برای دانلود پشتیبان)
    pub fn call_bytes(&self, method: &str, path: &str, token: &str, body: &[u8]) -> (u16, Vec<u8>, Option<String>) {
        let rep = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch(&self.0, method, path, "", token, body)
        })).unwrap_or_else(|_| err(500, "خطای داخلی برنامه"));
        rep.into_bytes()
    }
    /// خواندن فایل اکسل (payload باینری مسیر مستقیم)
    pub fn xlsx(&self, token: &str, data: &[u8]) -> (u16, J) {
        let rep = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch(&self.0, "POST", "/api/xlsx", "", token, data)
        })).unwrap_or_else(|_| err(500, "خطای داخلی برنامه"));
        rep.into_json()
    }
    /// بازیابی از بایت‌های فایل پشتیبان
    pub fn restore(&self, token: &str, data: &[u8]) -> (u16, J) {
        let rep = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch(&self.0, "POST", "/api/restore", "", token, data)
        })).unwrap_or_else(|_| err(500, "خطای داخلی برنامه"));
        rep.into_json()
    }
}
