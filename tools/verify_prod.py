#!/usr/bin/env python3
"""Pre-release production verification suite for Hesabyar.

Checks:
1. JavaScript syntax in ui/index.html via `node --check`.
2. Full SQLite schema migrations (schema.sql .. schema9.sql) + integrity_check + FK check.
3. Double-entry accounting invariants (unbalanced voucher rejection, bal_summary update,
   stock_bal update, mismatched subledger trigger rejection).
4. Critical UI SQL queries against the live migrated schema.
5. Security configuration hygiene (CSP enabled, no hardcoded Temp linker paths,
   no insecure external http:// URLs, HTTPS enforced on update downloads).
"""

import json
import os
import re
import sqlite3
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UI_PATH = os.path.join(ROOT, "ui", "index.html")
TAURI_CONF = os.path.join(ROOT, "src-tauri", "tauri.conf.json")
CARGO_CFG = os.path.join(ROOT, ".cargo", "config.toml")
LICENSE_RS = os.path.join(ROOT, "src", "license.rs")

PASS = 0
FAIL = 0


def check(name: str, ok: bool, detail: str = ""):
    global PASS, FAIL
    if ok:
        PASS += 1
        print(f"[PASS] {name}")
    else:
        FAIL += 1
        print(f"[FAIL] {name}" + (f" -> {detail}" if detail else ""))


def test_js_syntax():
    html = open(UI_PATH, encoding="utf-8").read()
    scripts = re.findall(r"<script[^>]*>([\s\S]*?)</script>", html)
    js = "\n".join(scripts)
    with tempfile.NamedTemporaryFile("w", suffix=".js", delete=False, encoding="utf-8") as f:
        f.write(js)
        tmp = f.name
    try:
        r = subprocess.run(["node", "--check", tmp], capture_output=True, text=True)
        check("JS syntax (ui/index.html)", r.returncode == 0, r.stderr.strip())
    finally:
        os.remove(tmp)


def test_sqlite_invariants():
    db = sqlite3.connect(":memory:")
    db.execute("PRAGMA foreign_keys=ON;")
    for s in [
        "schema.sql",
        "schema2.sql",
        "schema3.sql",
        "schema4.sql",
        "schema5.sql",
        "schema6.sql",
        "schema7.sql",
        "schema8.sql",
        "schema9.sql",
    ]:
        with open(os.path.join(ROOT, "src", s), encoding="utf-8") as f:
            db.executescript(f.read())

    ok = db.execute("PRAGMA integrity_check").fetchone()[0]
    check("SQLite integrity_check", ok == "ok", ok)
    fk = db.execute("PRAGMA foreign_key_check").fetchall()
    check("SQLite foreign_key_check", len(fk) == 0, str(fk))

    db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/29')")
    yid = db.execute("SELECT id FROM fiscal_years").fetchone()[0]
    db.execute("INSERT INTO parties(code,name,type) VALUES('100001','مشتری تست','customer')")
    pid = db.execute("SELECT id FROM parties").fetchone()[0]
    wid = db.execute("SELECT id FROM warehouses LIMIT 1").fetchone()[0]
    db.execute("INSERT INTO products(code,name,unit,buy_price,sell_price) VALUES('P1','کالای تست','عدد',100,150)")
    prid = db.execute("SELECT id FROM products").fetchone()[0]
    a1201 = db.execute("SELECT id FROM accounts WHERE code='1201'").fetchone()[0]
    a6101 = db.execute("SELECT id FROM accounts WHERE code='6101'").fetchone()[0]
    a1301 = db.execute("SELECT id FROM accounts WHERE code='1301'").fetchone()[0]

    # Unbalanced voucher must be rejected
    db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/10','manual','unbal')", (yid,))
    vid = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,1,?,?,1000,0)", (vid, a1201, pid))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,2,?,0,900)", (vid, a6101))
    try:
        db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))
        rejected = False
    except sqlite3.IntegrityError:
        rejected = True
    check("Unbalanced voucher rejected by trigger", rejected)

    # Balanced voucher updates bal_summary
    db.execute("UPDATE voucher_lines SET credit=1000 WHERE voucher_id=? AND row_no=2", (vid,))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))
    bal = db.execute(
        "SELECT COALESCE(SUM(debit-credit),0) FROM bal_summary WHERE year_id=? AND account_id=? AND party_id=?",
        (yid, a1201, pid),
    ).fetchone()[0]
    check("Balanced voucher updates bal_summary", bal == 1000, f"got {bal}")

    # Stock move updates stock_bal
    db.execute(
        "INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total) VALUES(?, 'buy', 1, '1405/01/10', ?, ?, 1000, 1000)",
        (yid, pid, wid),
    )
    did = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/10',10,1000)", (did, prid, wid))
    qty, val = db.execute("SELECT qty, value FROM stock_bal WHERE product_id=? AND warehouse_id=?", (prid, wid)).fetchone()
    check("Stock move updates stock_bal", qty == 10 and val == 1000, f"got ({qty}, {val})")

    # Subledger trigger rejects mismatched account
    db.execute("INSERT INTO subledgers(account_id,code,name,kind,active) VALUES(?, '001', 'تفصیلی تست', 'general', 1)", (a6101,))
    sub_id = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    try:
        db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/11','manual','bad sub')", (yid,))
        vid2 = db.execute("SELECT last_insert_rowid()").fetchone()[0]
        db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,sub_id,debit,credit) VALUES(?,1,?,?,500,0)", (vid2, a1301, sub_id))
        sub_rejected = False
    except sqlite3.IntegrityError:
        sub_rejected = True
    check("Mismatched subledger rejected by trigger", sub_rejected)

    # Critical UI SQL queries
    try:
        db.execute(
            "SELECT d.id,d.no,d.date,d.total,d.vat,p.name pname,COALESCE(p.economic_code,p.national_id,'') tid "
            "FROM documents d LEFT JOIN parties p ON p.id=d.party_id "
            "WHERE d.kind='sale' AND NOT EXISTS (SELECT 1 FROM tax_invoices t WHERE t.doc_id=d.id) ORDER BY d.id DESC LIMIT 50"
        ).fetchall()
        db.execute(
            "SELECT * FROM (SELECT l.id,l.date,v.no vno,v.kind vk,COALESCE(l.description,v.description) d,doc.no docno,doc.description docdesc,"
            "(SELECT GROUP_CONCAT(t.title,'، ') FROM doc_pay dp JOIN treasuries t ON t.id=dp.treasury_id WHERE dp.doc_id=doc.id) tnames,"
            "l.debit,l.credit,SUM(l.debit-l.credit) OVER (ORDER BY l.date,v.no,l.id) run "
            "FROM voucher_lines l JOIN vouchers v ON v.id=l.voucher_id AND v.status='posted' "
            "JOIN accounts a ON a.id=l.account_id AND a.stmt=1 LEFT JOIN documents doc ON doc.voucher_id=v.id "
            "WHERE l.party_id=? AND l.year_id=? AND l.date<=?) WHERE date>=? ORDER BY date,vno,id",
            (pid, yid, "1405/12/29", "1405/01/01"),
        ).fetchall()
        db.execute(
            "SELECT DISTINCT a.code FROM documents d JOIN voucher_lines l ON l.voucher_id=d.voucher_id "
            "JOIN accounts a ON a.id=l.account_id WHERE d.id=? AND a.code IN ('1301','1304','1306') LIMIT 1",
            (did,),
        ).fetchall()
        check("Critical UI SQL queries", True)
    except Exception as e:
        check("Critical UI SQL queries", False, str(e))


def test_security_hygiene():
    with open(TAURI_CONF, encoding="utf-8") as f:
        conf = json.load(f)
    csp = conf.get("app", {}).get("security", {}).get("csp")
    check("Tauri CSP enabled", bool(csp) and "default-src" in str(csp), f"csp={csp}")

    cfg_text = open(CARGO_CFG, encoding="utf-8").read()
    active_lines = [l for l in cfg_text.splitlines() if not l.strip().startswith("#")]
    check(
        "No hardcoded Temp linker in .cargo/config.toml",
        "temp" not in "\n".join(active_lines).lower(),
        cfg_text.strip(),
    )

    ui_text = open(UI_PATH, encoding="utf-8").read()
    check("No insecure http:// URL in ui/index.html", "http://" not in ui_text)

    lic_text = open(LICENSE_RS, encoding="utf-8").read()
    check("HTTPS enforced on update downloads", 'starts_with("https://")' in lic_text)


if __name__ == "__main__":
    test_js_syntax()
    test_sqlite_invariants()
    test_security_hygiene()
    print(f"\nSummary: {PASS} passed, {FAIL} failed")
    sys.exit(1 if FAIL else 0)
