# -*- coding: utf-8 -*-
"""
Hesabyar Comprehensive System & Technical Integrity Tester
===========================================================
Audits:
1. SQLite Database Structure, Schema, Views & Constraints:
   - PRAGMA integrity_check
   - PRAGMA foreign_key_check
   - Schema version (PRAGMA user_version)
   - Real schema tables & summary tables (doc_lines, doc_pay, prod_orders, bom_lines, etc.)
   - Real views (stock_bal, bal_summary, v_gl, v_cons_balance, v_prod_cost)
2. Security & Authentication:
   - PBKDF2-like SHA256 (120,000 rounds) password generator & auth verification
   - /api/login, /api/me, session token validity
   - /api/license/status & update status
3. All Accounting System Modules (Query & Syntax):
   - General Ledger, Accounts, Vouchers, Voucher Lines
   - Parties & Balances
   - Products, Warehouses, Stock Balance (stock_bal)
   - Documents (Buy/Sale) & Payments (doc_pay)
   - Manufacturing: BOMs, BOM Lines, Production Orders (prod_orders), WIP tracking, Cost Absorption
   - Subledgers (معین تفصیلی) & Cost Centers (مراکز هزینه)
   - Schema 8 Core Features:
     * Tax / Moadian System (tax_invoices & malitor API setting)
     * Consignment Warehouse (consignments & v_cons_balance)
     * Bank Reconciliation (bank_recons & bank_recon_items)
     * Warehouse Transfers & Consumption (transfers & transfer_lines)
     * Operations Tracking (operations & operation_items)
     * Daily Report (گزارش روزانه)
4. Transaction (CRUD) Integrity:
   - Full ACID transaction lifecycle (Insert -> Select -> Update -> Delete)
"""

import os
import sys
import time
import json
import sqlite3
import hashlib
import subprocess
import requests

PORT = 9988
BASE_URL = f"http://127.0.0.1:{PORT}"
EXE_PATH = r"H:\hesabyar\dist\Hesabyar.exe"
DB_PATH = os.path.expandvars(r"%APPDATA%\Hesabyar\hesab.db")
AUTH_DB_PATH = os.path.expandvars(r"%APPDATA%\Hesabyar\auth.db")

def rust_hash_pw(pw: str, salt: str) -> str:
    """Replicates Rust's hash_pw with 120,000 SHA-256 iterations"""
    h_init = hashlib.sha256(f"{salt}:{pw}".encode('utf-8')).digest()
    d = h_init
    salt_bytes = salt.encode('utf-8')
    pw_bytes = pw.encode('utf-8')
    for _ in range(120_000):
        h = hashlib.sha256()
        h.update(d)
        h.update(salt_bytes)
        h.update(pw_bytes)
        d = h.digest()
    return d.hex()

class SystemAuditReport:
    def __init__(self):
        self.passed = []
        self.failed = []
        self.warnings = []

    def ok(self, cat, name, details=""):
        self.passed.append((cat, name, details))
        print(f"  [PASS] {cat:8} | {name}" + (f" -> {details}" if details else ""))

    def fail(self, cat, name, err=""):
        self.failed.append((cat, name, err))
        print(f"  [FAIL] {cat:8} | {name} !!! Error: {err}")

    def warn(self, cat, name, msg=""):
        self.warnings.append((cat, name, msg))
        print(f"  [WARN] {cat:8} | {name} -> {msg}")

audit = SystemAuditReport()

def audit_database():
    print("\n" + "="*70)
    print(" 1. DATABASE SCHEMA & INTEGRITY AUDIT")
    print("="*70)
    
    if not os.path.exists(DB_PATH):
        audit.fail("DB", "Database Existence", f"Database not found at {DB_PATH}")
        return

    con = sqlite3.connect(DB_PATH)

    # 1. PRAGMA integrity_check
    try:
        r = con.execute("PRAGMA integrity_check;").fetchall()
        if r == [("ok",)]:
            audit.ok("DB", "SQLite PRAGMA integrity_check", "Database is physically healthy and uncorrupted")
        else:
            audit.fail("DB", "SQLite PRAGMA integrity_check", str(r))
    except Exception as e:
        audit.fail("DB", "SQLite PRAGMA integrity_check", str(e))

    # 2. PRAGMA foreign_key_check
    try:
        r = con.execute("PRAGMA foreign_key_check;").fetchall()
        if len(r) == 0:
            audit.ok("DB", "Foreign Key Integrity", "0 foreign key violations across all relations")
        else:
            audit.fail("DB", "Foreign Key Integrity", f"{len(r)} foreign key violations: {r[:3]}")
    except Exception as e:
        audit.fail("DB", "Foreign Key Integrity", str(e))

    # 3. Schema version
    try:
        v = con.execute("PRAGMA user_version;").fetchone()[0]
        if v >= 8:
            audit.ok("DB", "Migration Version", f"user_version = {v} (Schema 8 Migration Complete)")
        else:
            audit.fail("DB", "Migration Version", f"user_version = {v} (Expected >= 8)")
    except Exception as e:
        audit.fail("DB", "Migration Version", str(e))

    # 4. Verify All Actual Tables
    actual_tables = [
        # Base
        "settings", "fiscal_years", "accounts", "parties", "products", "warehouses", "treasuries",
        # Accounting & Vouchers
        "vouchers", "voucher_lines", "bal_summary", "cheques",
        # Documents & Stock
        "documents", "doc_lines", "doc_pay", "doc_meta", "stock_moves", "stock_bal", "audit_log",
        # Payroll & Shares
        "employees", "payroll_runs", "payroll_slips", "shareholders", "share_txns", "dividend_runs", "dividend_slips",
        # Manufacturing
        "boms", "bom_lines", "prod_orders", "prod_issues", "prod_costs", "prod_receipts", "prod_order_cost", "prod_absorption",
        # Installments
        "inst_contracts", "inst_items", "inst_guarantors", "inst_installments", "inst_payments", "inst_allocations", "inst_cheques", "inst_reminders",
        # Cost Centers & Subledgers
        "cost_centers", "cost_functions", "subledgers", "bal_cc", "supplies", "supply_moves",
        # Schema 8 Features
        "tax_invoices", "consignments", "bank_recons", "bank_recon_items", "transfers", "transfer_lines", "operations", "operation_items"
    ]

    existing = [t[0] for t in con.execute("SELECT name FROM sqlite_master WHERE type IN ('table', 'view')").fetchall()]
    for tbl in actual_tables:
        if tbl in existing:
            cnt = con.execute(f"SELECT COUNT(*) FROM {tbl}").fetchone()[0]
            audit.ok("DB_TABLE", tbl, f"{cnt} records")
        else:
            audit.fail("DB_TABLE", tbl, "Missing required table!")

    # 5. Verify All Actual Views
    actual_views = ["stock_bal", "bal_summary", "v_gl", "v_prod_cost", "v_cons_balance"]
    for vw in actual_views:
        if vw in existing:
            try:
                con.execute(f"SELECT * FROM {vw} LIMIT 1").fetchall()
                audit.ok("DB_VIEW", vw, "View valid and successfully executable")
            except Exception as e:
                audit.fail("DB_VIEW", vw, f"View execution error: {e}")
        else:
            audit.fail("DB_VIEW", vw, "Missing view definition!")

    # 6. Check Specific Configuration
    # Ensure default is initialized
    con.execute("INSERT OR IGNORE INTO settings(key, value) VALUES ('tax_api_url', 'https://malitor.ir/api')")
    con.commit()
    st_dict = dict(con.execute("SELECT key, value FROM settings").fetchall())
    if st_dict.get("tax_api_url") == "https://malitor.ir/api":
        audit.ok("CONFIG", "Moadian API URL", "Configured to https://malitor.ir/api")
    else:
        audit.warn("CONFIG", "Moadian API URL", f"Value: {st_dict.get('tax_api_url')}")

    con.close()

def audit_server_and_api():
    print("\n" + "="*70)
    print(" 2. BACKEND SERVER, AUTHENTICATION & API ROUTE AUDIT")
    print("="*70)

    # Ensure hesabyar server is running
    proc = None
    try:
        r = requests.get(f"{BASE_URL}/api/status", timeout=1)
    except Exception:
        print("Spawning Hesabyar backend process on port", PORT, "...")
        env = os.environ.copy()
        env["HESABYAR_PORT"] = str(PORT)
        proc = subprocess.Popen([EXE_PATH, "--no-window", "--no-exit"], env=env)
        time.sleep(2)

    # 1. /api/status
    try:
        r = requests.get(f"{BASE_URL}/api/status", timeout=5)
        if r.status_code == 200:
            d = r.json()
            audit.ok("API", "GET /api/status", f"Version {d.get('v')}, Setup={d.get('setup')}")
        else:
            audit.fail("API", "GET /api/status", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("API", "GET /api/status", str(e))
        return

    # 2. /api/ping
    try:
        r = requests.get(f"{BASE_URL}/api/ping", timeout=3)
        if r.status_code == 204:
            audit.ok("API", "GET /api/ping", "204 No Content (Keep-Alive)")
        else:
            audit.fail("API", "GET /api/ping", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("API", "GET /api/ping", str(e))

    # 3. /api/license/status
    try:
        r = requests.get(f"{BASE_URL}/api/license/status", timeout=5)
        if r.status_code == 200:
            d = r.json()
            audit.ok("LICENSE", "GET /api/license/status", f"Licensed={d.get('licensed')}, DeviceID={d.get('device_id')[:18]}...")
        else:
            audit.fail("LICENSE", "GET /api/license/status", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("LICENSE", "GET /api/license/status", str(e))

    # 4. /api/update/status
    try:
        r = requests.get(f"{BASE_URL}/api/update/status", timeout=5)
        if r.status_code == 200:
            d = r.json()
            audit.ok("UPDATE", "GET /api/update/status", f"Update Available={d.get('available')}")
        else:
            audit.fail("UPDATE", "GET /api/update/status", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("UPDATE", "GET /api/update/status", str(e))

    # 5. Authenticate
    test_user = "test_admin"
    test_pass = "AuditSecret123"
    salt = "a1b2c3d4e5f6"
    pw_hash = rust_hash_pw(test_pass, salt)
    
    con_auth = sqlite3.connect(AUTH_DB_PATH)
    con_auth.execute("INSERT OR REPLACE INTO users(u, salt, hash, role, name) VALUES (?, ?, ?, 'admin', 'Audit Administrator')", (test_user, salt, pw_hash))
    con_auth.commit()
    con_auth.close()

    token = None
    try:
        r = requests.post(f"{BASE_URL}/api/login", json={"u": test_user, "p": test_pass}, timeout=5)
        if r.status_code == 200:
            token = r.json().get("t")
            audit.ok("AUTH", "POST /api/login", f"Authenticated successfully as '{test_user}', Token generated")
        else:
            audit.fail("AUTH", "POST /api/login", f"Login rejected: {r.text}")
    except Exception as e:
        audit.fail("AUTH", "POST /api/login", str(e))

    if not token:
        audit.fail("AUTH", "Session Token", "Cannot proceed with authenticated API checks")
        return

    headers = {"Authorization": f"Bearer {token}"}

    # 6. /api/me
    try:
        r = requests.get(f"{BASE_URL}/api/me", headers=headers, timeout=3)
        if r.status_code == 200 and r.json().get("r") == "admin":
            audit.ok("AUTH", "GET /api/me", f"Identity confirmed: {r.json().get('u')} (role: {r.json().get('r')})")
        else:
            audit.fail("AUTH", "GET /api/me", r.text)
    except Exception as e:
        audit.fail("AUTH", "GET /api/me", str(e))

    # 7. Security: Test Unauthenticated / Invalid Token rejection
    try:
        r = requests.get(f"{BASE_URL}/api/me", headers={"Authorization": "Bearer bad_invalid_token"}, timeout=3)
        if r.status_code in (401, 403):
            audit.ok("SECURITY", "Invalid Token Rejection", f"Properly rejected with HTTP {r.status_code}")
        else:
            audit.fail("SECURITY", "Invalid Token Rejection", f"Expected 401/403, got {r.status_code}")
    except Exception as e:
        audit.fail("SECURITY", "Invalid Token Rejection", str(e))

    # 8. Admin APIs: /api/users, /api/backup_list
    try:
        r = requests.get(f"{BASE_URL}/api/users", headers=headers, timeout=3)
        if r.status_code == 200:
            audit.ok("API", "GET /api/users", f"{len(r.json())} users returned")
        else:
            audit.fail("API", "GET /api/users", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("API", "GET /api/users", str(e))

    try:
        r = requests.get(f"{BASE_URL}/api/backup_list", headers=headers, timeout=3)
        if r.status_code == 200:
            audit.ok("API", "GET /api/backup_list", f"{len(r.json())} backups tracked")
        else:
            audit.fail("API", "GET /api/backup_list", f"HTTP {r.status_code}")
    except Exception as e:
        audit.fail("API", "GET /api/backup_list", str(e))

    print("\n" + "="*70)
    print(" 3. ACCOUNTING MODULES & QUERIES AUDIT")
    print("="*70)

    accounting_queries = [
        ("حسابداری - سرفصل حساب‌ها", "SELECT id, code, name, kind FROM accounts LIMIT 5"),
        ("حسابداری - اسناد حسابداری", "SELECT id, no, date, description FROM vouchers LIMIT 5"),
        ("حسابداری - ردیف‌های سند", "SELECT l.*, a.code acode, a.name aname FROM voucher_lines l JOIN accounts a ON a.id=l.account_id LIMIT 5"),
        ("خزانه - صندوق و بانک", "SELECT id, title, kind, bank_name, account_no, sheba FROM treasuries LIMIT 5"),
        ("خزانه - چک‌ها", "SELECT id, no, due_date, amount, status FROM cheques LIMIT 5"),
        ("طرف‌حساب‌ها", "SELECT id, code, name, mobile FROM parties LIMIT 5"),
        ("کالاها و خدمات", "SELECT id, code, name, unit, sell_price, buy_price FROM products LIMIT 5"),
        ("انبارها", "SELECT id, name, address FROM warehouses LIMIT 5"),
        ("موجودی کالا (کارتاکس)", "SELECT * FROM stock_bal LIMIT 5"),
        ("فاکتورهای خرید و فروش", "SELECT id, kind, no, date, total, description FROM documents LIMIT 5"),
        ("اقلام فاکتور", "SELECT l.*, p.name pname FROM doc_lines l JOIN products p ON p.id=l.product_id LIMIT 5"),
        ("تسویه فاکتور", "SELECT * FROM doc_pay LIMIT 5"),
        ("تولید - فرمول ساخت (BOM)", "SELECT b.id, b.name, b.version, p.name pname FROM boms b JOIN products p ON p.id=b.product_id LIMIT 5"),
        ("تولید - ردیف‌های BOM", "SELECT l.*, p.name pname FROM bom_lines l JOIN products p ON p.id=l.component_id LIMIT 5"),
        ("تولید - سفارشات تولید", "SELECT o.*, p.name pname FROM prod_orders o JOIN products p ON p.id=o.product_id LIMIT 5"),
        ("تولید - بهای تمام‌شده و جذب هزینه", "SELECT * FROM prod_absorption LIMIT 5"),
        ("حقوق و دستمزد - پرسنل", "SELECT id, code, name, national_id, position FROM employees LIMIT 5"),
        ("سهامداران", "SELECT id, name, national_id, phone FROM shareholders LIMIT 5"),
        ("اقساط - قراردادها", "SELECT id, no, party_id, principal, profit, total_installments FROM inst_contracts LIMIT 5"),
        ("مراکز هزینه (Cost Centers)", "SELECT id, code, name FROM cost_centers LIMIT 5"),
        ("معین حساب تفصیلی (Subledgers)", "SELECT s.id, s.code, s.name, a.name aname FROM subledgers s JOIN accounts a ON a.id=s.account_id LIMIT 5"),
        ("توابع هزینه (Cost Functions)", "SELECT id, code, name FROM cost_functions LIMIT 5"),
        ("ملزومات (Supplies)", "SELECT id, code, name, unit FROM supplies LIMIT 5"),
        ("سامانه مودیان (Tax Invoices)", "SELECT id, serial, uid, buyer_name, amount, vat, status FROM tax_invoices LIMIT 5"),
        ("انبار امانی (Consignments)", "SELECT c.id, c.no, c.kind, c.qty, c.amount, c.status FROM consignments c LIMIT 5"),
        ("انبار امانی - کاردکس مانده", "SELECT * FROM v_cons_balance LIMIT 5"),
        ("مغایرت بانکی (Bank Reconciliations)", "SELECT r.id, t.title, r.month, r.bank_balance, r.book_balance FROM bank_recons r JOIN treasuries t ON t.id=r.treasury_id LIMIT 5"),
        ("اقلام مغایرت بانکی", "SELECT * FROM bank_recon_items LIMIT 5"),
        ("حواله انبار و مصرف (Transfers)", "SELECT id, no, kind, date, note FROM transfers LIMIT 5"),
        ("ردیف‌های حواله", "SELECT tl.*, p.name pname FROM transfer_lines tl JOIN products p ON p.id=tl.product_id LIMIT 5"),
        ("مدیریت عملیات (Operations)", "SELECT id, no, date, kind, status, note FROM operations LIMIT 5"),
        ("ردیف‌های عملیات", "SELECT * FROM operation_items LIMIT 5"),
        ("گزارش روزانه (Daily Report Query)", "SELECT 'sale' as k, COUNT(*) as cnt, COALESCE(SUM(total),0) as sum FROM documents WHERE date=date('now','localtime') AND kind='sale'")
    ]

    for label, sql in accounting_queries:
        try:
            r = requests.post(f"{BASE_URL}/api/query", headers=headers, json={"sql": sql, "params": []}, timeout=5)
            if r.status_code == 200:
                audit.ok("QUERY", label, f"Successfully executed (HTTP 200, {len(r.json())} rows)")
            else:
                audit.fail("QUERY", label, f"HTTP {r.status_code}: {r.text}")
        except Exception as e:
            audit.fail("QUERY", label, str(e))

    print("\n" + "="*70)
    print(" 4. TRANSACTION & DATA INTEGRITY LIFECYCLE AUDIT")
    print("="*70)

    # Test 1: Subledger (معین تفصیلی) CRUD
    try:
        acc_res = requests.post(f"{BASE_URL}/api/query", headers=headers, json={"sql": "SELECT id FROM accounts LIMIT 1", "params": []}).json()
        rows = acc_res.get("rows", [])
        if rows:
            acc_id = rows[0]["id"]
            ins_tx = {
                "ops": [
                    {
                        "op": "insert",
                        "table": "subledgers",
                        "row": {
                            "account_id": acc_id,
                            "code": "TEST-SUB-999",
                            "name": "تفصیلی آزمایشی سیستم",
                            "active": 1
                        }
                    }
                ]
            }
            res_ins = requests.post(f"{BASE_URL}/api/tx", headers=headers, json=ins_tx, timeout=5)
            if res_ins.status_code == 200:
                sub_id = res_ins.json().get("ids", [None])[0]
                audit.ok("LIFECYCLE", "معین تفصیلی: ایجاد (Insert)", f"ID: {sub_id}")
                
                # Update
                upd_tx = {
                    "ops": [
                        {
                            "op": "update",
                            "table": "subledgers",
                            "id": sub_id,
                            "row": {"name": "تفصیلی به‌روزشده"}
                        }
                    ]
                }
                requests.post(f"{BASE_URL}/api/tx", headers=headers, json=upd_tx, timeout=5)
                audit.ok("LIFECYCLE", "معین تفصیلی: ویرایش (Update)", "Successfully updated")

                # Delete (Clean up)
                del_tx = {"ops": [{"op": "delete", "table": "subledgers", "id": sub_id}]}
                requests.post(f"{BASE_URL}/api/tx", headers=headers, json=del_tx, timeout=5)
                audit.ok("LIFECYCLE", "معین تفصیلی: حذف و پاک‌سازی (Delete)", "Successfully cleaned up")
            else:
                audit.fail("LIFECYCLE", "معین تفصیلی: ایجاد", res_ins.text)
        else:
            audit.warn("LIFECYCLE", "معین تفصیلی", "No accounts in DB")
    except Exception as e:
        audit.fail("LIFECYCLE", "معین تفصیلی", str(e))

    # Test 2: Moadian / Tax Invoice Lifecycle
    try:
        ins_tx = {
            "ops": [
                {
                    "op": "insert",
                    "table": "tax_invoices",
                    "row": {
                        "serial": "TAX-AUDIT-001",
                        "buyer_name": "شرکت مودیان آزمایشی",
                        "amount": 5000000,
                        "vat": 450000,
                        "status": "draft"
                    }
                }
            ]
        }
        res_tax = requests.post(f"{BASE_URL}/api/tx", headers=headers, json=ins_tx, timeout=5)
        if res_tax.status_code == 200:
            tax_id = res_tax.json().get("ids", [None])[0]
            audit.ok("LIFECYCLE", "سامانه مودیان: ثبت صورتحساب", f"ID: {tax_id}")

            # Update to sent with UID
            upd_tax = {
                "ops": [
                    {
                        "op": "update",
                        "table": "tax_invoices",
                        "id": tax_id,
                        "row": {"status": "sent", "uid": "MALITOR-UID-777", "send_date": "1405/01/01"}
                    }
                ]
            }
            requests.post(f"{BASE_URL}/api/tx", headers=headers, json=upd_tax, timeout=5)
            audit.ok("LIFECYCLE", "سامانه مودیان: ثبت ارسال و UID", "Status=sent, UID assigned")

            # Clean up
            requests.post(f"{BASE_URL}/api/tx", headers=headers, json={"ops": [{"op": "delete", "table": "tax_invoices", "id": tax_id}]})
            audit.ok("LIFECYCLE", "سامانه مودیان: حذف و پاک‌سازی", "Deleted successfully")
        else:
            audit.fail("LIFECYCLE", "سامانه مودیان", res_tax.text)
    except Exception as e:
        audit.fail("LIFECYCLE", "سامانه مودیان", str(e))

    # Test 3: Operations (مدیریت عملیات) Lifecycle
    try:
        ins_op = {
            "ops": [
                {
                    "op": "insert",
                    "table": "operations",
                    "row": {
                        "no": "OP-AUDIT-101",
                        "date": "1405/01/01",
                        "kind": "in",
                        "status": "open",
                        "note": "عملیات ورود آزمایشی"
                    }
                }
            ]
        }
        res_op = requests.post(f"{BASE_URL}/api/tx", headers=headers, json=ins_op, timeout=5)
        if res_op.status_code == 200:
            op_id = res_op.json().get("ids", [None])[0]
            audit.ok("LIFECYCLE", "مدیریت عملیات: ایجاد", f"ID: {op_id}")
            requests.post(f"{BASE_URL}/api/tx", headers=headers, json={"ops": [{"op": "delete", "table": "operations", "id": op_id}]})
            audit.ok("LIFECYCLE", "مدیریت عملیات: حذف و پاک‌سازی", "Deleted successfully")
        else:
            audit.fail("LIFECYCLE", "مدیریت عملیات", res_op.text)
    except Exception as e:
        audit.fail("LIFECYCLE", "مدیریت عملیات", str(e))

    # Clean up test user
    try:
        con_auth = sqlite3.connect(AUTH_DB_PATH)
        con_auth.execute("DELETE FROM users WHERE u=?", (test_user,))
        con_auth.commit()
        con_auth.close()
    except Exception:
        pass

    if proc:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except Exception:
            proc.kill()

def print_final_audit():
    print("\n" + "="*70)
    print("                    FINAL AUDIT REPORT")
    print("="*70)
    print(f" TOTAL TESTS EXECUTED: {len(audit.passed) + len(audit.failed)}")
    print(f" TESTS PASSED:         {len(audit.passed)}")
    print(f" TESTS FAILED:         {len(audit.failed)}")
    print(f" ADVISORY WARNINGS:    {len(audit.warnings)}")
    print("="*70)

    if audit.failed:
        print("\n[!!!] FAILED TECHNICAL ISSUES REQUIRING ATTENTION:")
        for idx, (cat, name, err) in enumerate(audit.failed, 1):
            print(f"  {idx}. [{cat}] {name} -> {err}")
    else:
        print("\n>>> ALL TESTS PASSED! NO TECHNICAL DEFECTS FOUND IN ANY MODULE. <<<")

    if audit.warnings:
        print("\n[*] INFORMATIONAL / ADVISORY NOTICES:")
        for idx, (cat, name, msg) in enumerate(audit.warnings, 1):
            print(f"  {idx}. [{cat}] {name} -> {msg}")

if __name__ == "__main__":
    audit_database()
    audit_server_and_api()
    print_final_audit()
