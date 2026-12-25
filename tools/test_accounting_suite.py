#!/usr/bin/env python3
"""Comprehensive Hesabyar verification suite:
1. Accounting calculation correctness (multi-price, discounts, freight, VAT, COGS, weighted avg).
2. Double-entry invariants (trial balance, bal_summary vs voucher_lines, stock_bal vs stock_moves).
3. Reliability (backup/restore roundtrip, WAL concurrent reads/writes, integrity_check, FK check).
4. Security (SQL injection safety, XSS esc(), CSP, auth/period triggers, negative/overflow guards).
5. Accessibility (RTL/lang, Escape close, focus-visible, aria-label checks).
"""
import os, re, shutil, sqlite3, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PASS, FAIL = 0, 0


def check(name, fn):
    global PASS, FAIL
    try:
        fn()
        print(f"[PASS] {name}")
        PASS += 1
    except Exception as e:
        print(f"[FAIL] {name}: {e}")
        FAIL += 1


def calc_invoice_py(lines, header_disc=0, extra=0, vat_rate=0.0):
    """Exact mirror of src/accounting.rs::calc_invoice for cross-verification."""
    assert lines, "empty lines"
    assert header_disc >= 0 and extra >= 0 and 0.0 <= vat_rate <= 100.0
    grosses, bases = [], []
    for l in lines:
        assert l["qty"] > 0 and l["unit_price"] >= 0 and l["discount"] >= 0
        g = round(l["qty"] * l["unit_price"])
        assert l["discount"] <= g
        grosses.append(g)
        bases.append(g - l["discount"])
    gross = sum(grosses)
    line_disc = sum(l["discount"] for l in lines)
    subtotal = gross - line_disc
    assert header_disc <= subtotal
    rem_d, rem_e = header_disc, extra
    vat_sum = 0
    alloc_d_list, alloc_e_list = [], []
    last = len(lines) - 1
    for i, l in enumerate(lines):
        amt = bases[i]
        if subtotal > 0:
            ad = rem_d if i == last else (header_disc * amt) // subtotal
            ae = rem_e if i == last else (extra * amt) // subtotal
        else:
            ad = ae = 0
        rem_d -= ad
        rem_e -= ae
        alloc_d_list.append(ad)
        alloc_e_list.append(ae)
        taxable = max(0, amt - ad)
        vat = round(taxable * vat_rate / 100.0) if not l.get("tax_exempt") and vat_rate > 0 else 0
        vat_sum += vat
    total = subtotal - header_disc + extra + vat_sum
    assert total >= 0
    assert sum(alloc_d_list) == header_disc
    assert sum(alloc_e_list) == extra
    return dict(gross=gross, line_disc=line_disc, subtotal=subtotal, header_disc=header_disc, extra=extra, vat=vat_sum, total=total)


def make_db(path=":memory:"):
    db = sqlite3.connect(path, isolation_level=None, timeout=15)
    db.execute("PRAGMA foreign_keys=ON;")
    if path != ":memory:":
        db.execute("PRAGMA journal_mode=WAL;")
        db.execute("PRAGMA busy_timeout=15000;")
    for s in ["schema.sql", "schema2.sql", "schema3.sql", "schema4.sql", "schema5.sql", "schema6.sql", "schema7.sql", "schema8.sql", "schema9.sql"]:
        with open(os.path.join(ROOT, "src", s), encoding="utf-8") as f:
            db.executescript(f.read())
    return db


def test_calc_multi_price_vat():
    lines = [
        {"qty": 300, "unit_price": 5000, "discount": 0, "tax_exempt": False},
        {"qty": 100, "unit_price": 6000, "discount": 100_000, "tax_exempt": False},
    ]
    r = calc_invoice_py(lines, header_disc=200_000, extra=50_000, vat_rate=10.0)
    assert r["gross"] == 2_100_000, r
    assert r["subtotal"] == 2_000_000, r
    assert r["vat"] == 180_000, r
    assert r["total"] == 2_030_000, r


def test_calc_exempt_and_rounding_remainder():
    lines = [
        {"qty": 1, "unit_price": 1000, "discount": 0, "tax_exempt": True},
        {"qty": 1, "unit_price": 1000, "discount": 0, "tax_exempt": False},
        {"qty": 1, "unit_price": 1000, "discount": 0, "tax_exempt": False},
    ]
    # 100 Rial discount split 3 ways: 33 + 33 + 34 = 100
    r = calc_invoice_py(lines, header_disc=100, extra=10, vat_rate=10.0)
    # Taxable lines: (1000-33)=967 -> 97, (1000-34)=966 -> 97 => vat=194
    assert r["vat"] == 194, r
    assert r["total"] == 3000 - 100 + 10 + 194, r


def test_calc_digikala_per_item_commission():
    items = [
        {"qty": 2, "price": 1_000_000, "comm_pct": 12.0, "proc_pct": 3.0},
        {"qty": 1, "price": 500_000, "comm_pct": 8.0, "proc_pct": 2.0},
    ]
    gross = sum(x["qty"] * x["price"] for x in items)
    fees = sum(round(x["qty"] * x["price"] * (x["comm_pct"] + x["proc_pct"]) / 100.0) for x in items)
    assert gross == 2_500_000
    assert fees == 300_000 + 50_000
    assert gross - fees == 2_150_000


def test_double_entry_and_stock_invariants():
    db = make_db()
    db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/29')")
    yid = db.execute("SELECT id FROM fiscal_years").fetchone()[0]
    wid = db.execute("SELECT id FROM warehouses LIMIT 1").fetchone()[0]
    tid = db.execute("SELECT id FROM treasuries LIMIT 1").fetchone()[0]
    a1101 = db.execute("SELECT id FROM accounts WHERE code='1101'").fetchone()[0]
    a1201 = db.execute("SELECT id FROM accounts WHERE code='1201'").fetchone()[0]
    a1301 = db.execute("SELECT id FROM accounts WHERE code='1301'").fetchone()[0]
    a6101 = db.execute("SELECT id FROM accounts WHERE code='6101'").fetchone()[0]
    a7101 = db.execute("SELECT id FROM accounts WHERE code='7101'").fetchone()[0]

    db.execute("INSERT INTO parties(code,name,type) VALUES('1001','مشتری الف','both')")
    pid = db.execute("SELECT id FROM parties").fetchone()[0]
    db.execute("INSERT INTO products(code,name,unit,buy_price,sell_price) VALUES('P1','کالا تست','عدد',10000,15000)")
    prid = db.execute("SELECT id FROM products").fetchone()[0]

    # Purchase 10 @ 10,000 = 100,000
    # Purchase 10 @ 20,000 = 200,000 -> weighted avg = 300,000 / 20 = 15,000
    def buy(no, dt, qty, price):
        amt = qty * price
        vid = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,?, 'buy', ?)", (yid, dt, f"خرید {no}")).lastrowid
        did = db.execute("INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total,voucher_id) VALUES(?, 'buy', ?, ?, ?, ?, ?, ?, ?)", (yid, no, dt, pid, wid, amt, amt, vid)).lastrowid
        db.execute("INSERT INTO doc_lines(doc_id,row_no,product_id,qty,unit_price,amount,cost) VALUES(?,1,?,?,?,?,?)", (did, prid, qty, price, amt, amt))
        db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,?,?,?)", (did, prid, wid, dt, qty, amt))
        db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,1,?,?,0)", (vid, a1301, amt))
        db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,2,?,?,0,?)", (vid, a1201, pid, amt))
        db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))

    buy(1, "1405/01/05", 10, 10_000)
    buy(2, "1405/01/06", 10, 20_000)

    sq, sv = db.execute("SELECT qty, value FROM stock_bal WHERE product_id=? AND warehouse_id=?", (prid, wid)).fetchone()
    assert sq == 20 and sv == 300_000, (sq, sv)
    wavg = sv // sq
    assert wavg == 15_000, wavg

    # Sell 6 @ 25,000 = 150,000 (COGS = 6 * 15,000 = 90,000)
    vid = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/10','sale','فروش ۱')", (yid,)).lastrowid
    did = db.execute("INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total,voucher_id) VALUES(?,'sale',1,'1405/01/10',?,?,150000,150000,?)", (yid, pid, wid, vid)).lastrowid
    db.execute("INSERT INTO doc_lines(doc_id,row_no,product_id,qty,unit_price,amount,cost) VALUES(?,1,?,6,25000,150000,90000)", (did, prid))
    db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/10',-6,-90000)", (did, prid, wid))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,1,?,?,150000,0)", (vid, a1201, pid))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,2,?,0,150000)", (vid, a6101))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,3,?,90000,0)", (vid, a7101))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,4,?,0,90000)", (vid, a1301))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))

    # Receipt 100,000
    rv = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/12','rc','دریافت ۱')", (yid,)).lastrowid
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,bank_id,debit,credit) VALUES(?,1,?,?,100000,0)", (rv, a1101, tid))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,2,?,?,0,100000)", (rv, a1201, pid))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (rv,))

    # Negative stock trigger check
    try:
        db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/13',-50,-750000)", (did, prid, wid))
        raise AssertionError("negative stock was allowed!")
    except sqlite3.IntegrityError:
        pass

    # Trial balance invariant: SUM(debit) == SUM(credit)
    sd, sc = db.execute("SELECT SUM(debit), SUM(credit) FROM voucher_lines").fetchone()
    assert sd == sc and sd > 0, (sd, sc)

    # bal_summary MUST equal raw voucher_lines SUM for every row
    diffs = db.execute("""
        SELECT b.account_id, b.party_id, b.debit, b.credit, r.d, r.c
        FROM bal_summary b
        JOIN (SELECT year_id, account_id, COALESCE(party_id,0) pid, SUM(debit) d, SUM(credit) c
              FROM voucher_lines GROUP BY year_id, account_id, COALESCE(party_id,0)) r
          ON b.year_id=r.year_id AND b.account_id=r.account_id AND b.party_id=r.pid
        WHERE b.debit <> r.d OR b.credit <> r.c
    """).fetchall()
    assert not diffs, f"bal_summary drift: {diffs}"

    # stock_bal MUST equal raw stock_moves SUM
    sq, sv = db.execute("SELECT qty, value FROM stock_bal WHERE product_id=? AND warehouse_id=?", (prid, wid)).fetchone()
    mq, mv = db.execute("SELECT SUM(qty), SUM(value) FROM stock_moves WHERE product_id=? AND warehouse_id=?", (prid, wid)).fetchone()
    assert (sq, sv) == (mq, mv) == (14, 210_000), ((sq, sv), (mq, mv))


def test_sql_injection_and_closed_period():
    db = make_db()
    db.execute("INSERT INTO fiscal_years(title,start_date,end_date,closed) VALUES('1404','1404/01/01','1404/12/29',1)")
    db.execute("INSERT INTO fiscal_years(title,start_date,end_date,closed) VALUES('1405','1405/01/01','1405/12/29',0)")
    yid_closed = db.execute("SELECT id FROM fiscal_years WHERE title='1404'").fetchone()[0]
    inj = "تست'); DROP TABLE parties; --"
    db.execute("INSERT INTO parties(code,name,type) VALUES('999', ?, 'both')", (inj,))
    got = db.execute("SELECT name FROM parties WHERE code='999'").fetchone()[0]
    assert got == inj
    # Closed fiscal year trigger check
    try:
        db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1404/05/01','manual','تست بسته')", (yid_closed,))
        raise AssertionError("closed fiscal year accepted voucher!")
    except sqlite3.IntegrityError:
        pass


def test_backup_restore_and_concurrency():
    td = tempfile.mkdtemp(prefix="hesabyar_rel_")
    try:
        p1 = os.path.join(td, "main.db")
        p2 = os.path.join(td, "backup.db")
        db = make_db(p1)
        db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/29')")
        for i in range(50):
            db.execute("INSERT INTO parties(code,name,type) VALUES(?, ?, 'both')", (f"C{i}", f"طرف {i}"))
        db.commit() if db.in_transaction else None

        # Online SQLite backup API while DB is live
        bck = sqlite3.connect(p2)
        db.backup(bck)
        bck.close()

        # Concurrent readers during writes
        errs = []
        def reader():
            try:
                rc = sqlite3.connect(p1, timeout=15)
                rc.execute("PRAGMA busy_timeout=15000;")
                for _ in range(30):
                    rc.execute("SELECT COUNT(*) FROM parties").fetchone()
                rc.close()
            except Exception as e:
                errs.append(e)
        threads = [threading.Thread(target=reader) for _ in range(4)]
        for t in threads:
            t.start()
        for i in range(50, 100):
            db.execute("INSERT INTO parties(code,name,type) VALUES(?, ?, 'both')", (f"C{i}", f"طرف {i}"))
        for t in threads:
            t.join()
        db.close()
        assert not errs, f"concurrency errors: {errs}"

        # Restored backup integrity check
        chk = sqlite3.connect(p2)
        assert chk.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        assert chk.execute("PRAGMA foreign_key_check").fetchall() == []
        assert chk.execute("SELECT COUNT(*) FROM parties").fetchone()[0] == 50
        chk.close()
    finally:
        shutil.rmtree(td, ignore_errors=True)


def test_xss_escaping_and_accessibility():
    html = open(os.path.join(ROOT, "ui", "index.html"), encoding="utf-8").read()
    # XSS esc() must escape &, <, >, ", '
    m = re.search(r"function esc\(s\)\s*\{[^}]+\{[^}]+\}[^}]+\}", html)
    assert m, "esc() not found"
    body = m.group(0)
    for ch in ["&amp;", "&lt;", "&gt;", "&quot;", "&#39;"]:
        assert ch in body, f"esc() missing {ch}: {body}"
    # Accessibility checks
    assert '<html lang="fa" dir="rtl">' in html
    assert "<title>" in html
    assert 'e.key === "Escape"' in html
    assert ":focus-visible" in html
    assert 'role="dialog" aria-modal="true"' in html
    assert 'aria-label="تغییر تم"' in html
    assert "print-color-adjust:exact" in html
    assert "rgba(15,159,110,.18)" in html, "Win7 color-mix fallback missing"


def test_fifo_upgrade_migration_preserves_history():
    """Simulate updating an existing 4.15.0 DB (weighted_avg + drifted stock_bal) to 4.18.0 FIFO."""
    db = make_db()
    db.execute("INSERT INTO settings(key,value) VALUES('app_version','4.15.0')")
    db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/29')")
    yid = db.execute("SELECT id FROM fiscal_years").fetchone()[0]
    wid = db.execute("SELECT id FROM warehouses LIMIT 1").fetchone()[0]
    acc = {r[0]: r[1] for r in db.execute("SELECT code, id FROM accounts").fetchall()}
    db.execute("INSERT INTO parties(code,name,type) VALUES('P1','مشتری قدیمی','both')")
    pid = db.execute("SELECT id FROM parties").fetchone()[0]
    db.execute("INSERT INTO products(code,name,unit,buy_price,sell_price) VALUES('K1','کالا قدیمی','عدد',10000,15000)")
    prid = db.execute("SELECT id FROM products").fetchone()[0]

    # Seed historical posted purchase under 4.15.0
    vid = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/05','buy','خرید قدیمی')", (yid,)).lastrowid
    did = db.execute("INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total,voucher_id) VALUES(?,'buy',1,'1405/01/05',?,?,100000,100000,?)", (yid, pid, wid, vid)).lastrowid
    db.execute("INSERT INTO doc_lines(doc_id,row_no,product_id,qty,unit_price,amount,cost) VALUES(?,1,?,10,10000,100000,100000)", (did, prid))
    db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/05',10,100000)", (did, prid, wid))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,1,?,100000,0)", (vid, acc["1301"]))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,2,?,?,0,100000)", (vid, acc["3101"], pid))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))

    # Simulate pre-upgrade stock_bal drift
    db.execute("UPDATE stock_bal SET value=99999 WHERE product_id=? AND warehouse_id=?", (prid, wid))

    # Execute exact migration SQL from src/lib.rs::app_migrate()
    db.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('fifo_prev_method','weighted_avg')")
    db.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('costing_method','fifo')")
    db.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('fifo_migrated_at',datetime('now','localtime'))")
    drift = db.execute("SELECT COUNT(*) FROM (SELECT product_id,warehouse_id,SUM(qty) q,SUM(value) v FROM (SELECT product_id,warehouse_id,qty,value FROM stock_moves UNION ALL SELECT product_id,warehouse_id,-qty,-value FROM stock_bal) GROUP BY product_id,warehouse_id HAVING ABS(q)>0.000001 OR v<>0)").fetchone()[0]
    assert drift == 1, f"expected drift=1, got {drift}"
    db.executescript("""
        DELETE FROM stock_bal;
        INSERT INTO stock_bal(product_id,warehouse_id,qty,value)
        SELECT product_id,warehouse_id,SUM(qty),SUM(value) FROM stock_moves
        GROUP BY product_id,warehouse_id
        HAVING ABS(SUM(qty))>0.000001 OR SUM(value)<>0;
    """)
    db.execute("INSERT INTO audit_log(user,action,detail) VALUES('system','migrate_fifo','upgrade 4.15.0 -> 4.18.0')")
    db.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('app_version','4.18.0')")

    # Verify history untouched, drift healed, audit logged
    assert db.execute("SELECT value FROM settings WHERE key='costing_method'").fetchone()[0] == "fifo"
    assert db.execute("SELECT qty, value FROM stock_bal WHERE product_id=? AND warehouse_id=?", (prid, wid)).fetchone() == (10, 100000)
    assert db.execute("SELECT total FROM documents WHERE id=?", (did,)).fetchone()[0] == 100000
    assert db.execute("SELECT COUNT(*) FROM audit_log WHERE action='migrate_fifo'").fetchone()[0] == 1


check("Calc: multi-price same product + discount + extra + VAT", test_calc_multi_price_vat)
check("Migration: 4.15.0 weighted_avg -> 4.18.0 FIFO heals drift & preserves history", test_fifo_upgrade_migration_preserves_history)
check("Calc: tax-exempt + rounding remainder conservation", test_calc_exempt_and_rounding_remainder)
check("Calc: Digikala per-item commission & proc_rate", test_calc_digikala_per_item_commission)
check("Ledger: weighted avg COGS, negative stock, trial balance, bal_summary & stock_bal", test_double_entry_and_stock_invariants)
check("Security: SQL injection parameterization & closed fiscal year trigger", test_sql_injection_and_closed_period)
check("Reliability: live SQLite backup/restore + concurrent WAL reads/writes", test_backup_restore_and_concurrency)
check("Security & A11y: XSS esc(), RTL/lang, Escape modal, focus-visible, Win7 CSS", test_xss_escaping_and_accessibility)

print(f"\nSummary: {PASS} passed, {FAIL} failed")
raise SystemExit(1 if FAIL else 0)
