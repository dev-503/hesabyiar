#!/usr/bin/env python3
"""High-volume SQLite accounting benchmark & query-plan analyzer for Hesabyar."""
import os, sqlite3, time, random

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys=ON;")
db.execute("PRAGMA synchronous=OFF;")
db.execute("PRAGMA journal_mode=MEMORY;")

for s in ["schema.sql","schema2.sql","schema3.sql","schema4.sql","schema5.sql","schema6.sql","schema7.sql","schema8.sql","schema9.sql"]:
    with open(os.path.join(ROOT, "src", s), encoding="utf-8") as f:
        db.executescript(f.read())

# Seed base entities
db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/29')")
yid = db.execute("SELECT id FROM fiscal_years").fetchone()[0]
wid = db.execute("SELECT id FROM warehouses LIMIT 1").fetchone()[0]
tid = db.execute("SELECT id FROM treasuries LIMIT 1").fetchone()[0]

N_PARTIES = 500
N_PRODUCTS = 500
N_INVOICES = 2000
N_VOUCHERS = 3000  # total 5,000 vouchers (2,000 invoice + 3,000 manual/receipt)

t0 = time.perf_counter()
db.executemany(
    "INSERT INTO parties(code,name,type,mobile) VALUES(?,?,?,?)",
    [(str(100000 + i), f"طرف‌حساب {i}", "both", f"0912{i:07d}") for i in range(N_PARTIES)],
)
db.executemany(
    "INSERT INTO products(code,name,unit,buy_price,sell_price) VALUES(?,?,?,?,?)",
    [(str(200000 + i), f"کالا {i}", "عدد", 10000 + i * 10, 15000 + i * 15) for i in range(N_PRODUCTS)],
)

a1201 = db.execute("SELECT id FROM accounts WHERE code='1201'").fetchone()[0]
a6101 = db.execute("SELECT id FROM accounts WHERE code='6101'").fetchone()[0]
a1101 = db.execute("SELECT id FROM accounts WHERE code='1101'").fetchone()[0]
a7101 = db.execute("SELECT id FROM accounts WHERE code='7101'").fetchone()[0]
a1301 = db.execute("SELECT id FROM accounts WHERE code='1301'").fetchone()[0]
a8101 = db.execute("SELECT id FROM accounts WHERE code IN ('8101','8117') LIMIT 1").fetchone()[0]

pids = [r[0] for r in db.execute("SELECT id FROM parties").fetchall()]
prids = [r[0] for r in db.execute("SELECT id FROM products").fetchall()]

# Create 1 subledger
db.execute("INSERT INTO subledgers(account_id,code,name,kind,active) VALUES(?, '001', 'تفصیلی تست', 'general', 1)", (a6101,))
sub_id = db.execute("SELECT last_insert_rowid()").fetchone()[0]

# Disable triggers? NO! Keep ALL real accounting triggers active to test real write speed!
db.execute("BEGIN")
# Seed opening stock so real negative-stock trigger passes
cur = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,'1405/01/01','buy','موجودی اول دوره تست')", (yid,))
ov = cur.lastrowid
cur = db.execute("INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total,voucher_id) VALUES(?,'buy',1,'1405/01/01',?,?,0,0,?)", (yid, pids[0], wid, ov))
od = cur.lastrowid
tot_open = 0
for idx, prid in enumerate(prids, 1):
    q, c = 100, 100000
    tot_open += q * c
    db.execute("INSERT INTO doc_lines(doc_id,row_no,product_id,qty,unit_price,amount,cost) VALUES(?,?,?,?,?,?,?)", (od, idx, prid, q, c, q*c, q*c))
    db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/01',?,?)", (od, prid, wid, q, q*c))
db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,1,?,?,0)", (ov, a1301, tot_open))
db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,2,?,?,0,?)", (ov, a1201, pids[0], tot_open))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (ov,))

for i in range(1, N_INVOICES + 1):
    m = (i % 12) + 1
    d = (i % 28) + 1
    dt = f"1405/{m:02d}/{d:02d}"
    pid = pids[i % N_PARTIES]
    prid = prids[i % N_PRODUCTS]
    qty = 2
    price = 150000
    tot = qty * price
    cost = qty * 100000
    cur = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,?, 'sale', ?)", (yid, dt, f"فروش {i}"))
    vid = cur.lastrowid
    cur = db.execute(
        "INSERT INTO documents(year_id,kind,no,date,party_id,warehouse_id,subtotal,total,voucher_id) VALUES(?, 'sale', ?, ?, ?, ?, ?, ?, ?)",
        (yid, i, dt, pid, wid, tot, tot, vid),
    )
    did = cur.lastrowid
    db.execute("INSERT INTO doc_lines(doc_id,row_no,product_id,qty,unit_price,amount,cost) VALUES(?,1,?,?,?,?,?)", (did, prid, qty, price, tot, cost))
    db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,?,?,?)", (did, prid, wid, dt, -qty, -cost))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit,description) VALUES(?,1,?,?,?,0,?)", (vid, a1201, pid, tot, f"فروش {i}"))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,sub_id,debit,credit,description) VALUES(?,2,?,?,0,?,?)", (vid, a6101, sub_id, tot, f"فروش {i}"))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,3,?,?,0)", (vid, a7101, cost))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,debit,credit) VALUES(?,4,?,0,?)", (vid, a1301, cost))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))

for i in range(1, N_VOUCHERS + 1):
    m = (i % 12) + 1
    d = (i % 28) + 1
    dt = f"1405/{m:02d}/{d:02d}"
    pid = pids[i % N_PARTIES]
    amt = 100000
    cur = db.execute("INSERT INTO vouchers(year_id,date,kind,description) VALUES(?,?, 'rc', ?)", (yid, dt, f"دریافت {i}"))
    vid = cur.lastrowid
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,bank_id,debit,credit) VALUES(?,1,?,?,?,0)", (vid, a1101, tid, amt))
    db.execute("INSERT INTO voucher_lines(voucher_id,row_no,account_id,party_id,debit,credit) VALUES(?,2,?,?,0,?)", (vid, a1201, pid, amt))
    db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))
db.execute("COMMIT")
seed_ms = (time.perf_counter() - t0) * 1000
print(f"Seeded {N_INVOICES} invoices + {N_VOUCHERS} receipts (5,000 vouchers, 14,000 voucher_lines) in {seed_ms:.1f} ms")

db.execute("ANALYZE;")

queries = [
    ("pgDash monthly sales/buy",
     "SELECT substr(date,6,2) m, SUM(CASE WHEN kind='sale' THEN subtotal-discount ELSE -(subtotal-discount) END) sale, SUM(CASE WHEN kind='buy' THEN subtotal-discount ELSE -(subtotal-discount) END) buy FROM documents WHERE kind IN ('sale','sret','buy','bret') AND date BETWEEN '1405/01/01' AND '1405/12/29' GROUP BY m ORDER BY m", ()),
    ("pgDash recent documents",
     "SELECT d.id,d.kind,d.no,d.date,d.total,p.name pname FROM documents d LEFT JOIN parties p ON p.id=d.party_id ORDER BY d.id DESC LIMIT 12", ()),
    ("pgDocs sale list page 1",
     "SELECT d.*, p.name AS pname FROM documents d LEFT JOIN parties p ON p.id=d.party_id WHERE d.kind='sale' AND d.year_id=? ORDER BY d.date DESC, d.no DESC LIMIT 20 OFFSET 0", (yid,)),
    ("stmtView party statement",
     "SELECT * FROM (SELECT l.id,l.date,v.no vno,v.kind vk,COALESCE(l.description,v.description) d,doc.no docno,doc.description docdesc,(SELECT GROUP_CONCAT(t.title,'، ') FROM doc_pay dp JOIN treasuries t ON t.id=dp.treasury_id WHERE dp.doc_id=doc.id) tnames,l.debit,l.credit,SUM(l.debit-l.credit) OVER (ORDER BY l.date,v.no,l.id) run FROM voucher_lines l JOIN vouchers v ON v.id=l.voucher_id AND v.status='posted' JOIN accounts a ON a.id=l.account_id AND a.stmt=1 LEFT JOIN documents doc ON doc.voucher_id=v.id WHERE l.party_id=? AND l.year_id=? AND l.date<=?) WHERE date>=? ORDER BY date,vno,id", (pids[1], yid, "1405/12/29", "1405/01/01")),
    ("pgSubledgers balance",
     "SELECT x.*, (SELECT COALESCE(SUM(l.debit-l.credit),0) FROM voucher_lines l JOIN vouchers v ON v.id=l.voucher_id AND v.status='posted' WHERE l.sub_id=x.id) AS bal FROM subledgers x ORDER BY x.account_id, x.code LIMIT 30", ()),
    ("kardexView product",
     "SELECT * FROM (SELECT m.id,m.date,m.qty,m.value,d.kind,d.no,w.name wn,SUM(m.qty) OVER (ORDER BY m.date,m.id) rq,SUM(m.value) OVER (ORDER BY m.date,m.id) rv FROM stock_moves m JOIN documents d ON d.id=m.doc_id JOIN warehouses w ON w.id=m.warehouse_id WHERE m.product_id=? AND m.date<=?) WHERE date>=? ORDER BY date, id", (prids[1], "1405/12/29", "1405/01/01")),
    ("pgTax unsubmitted sales",
     "SELECT d.id,d.no,d.date,d.total,d.vat,p.name pname,COALESCE(p.economic_code,p.national_id,'') tid FROM documents d LEFT JOIN parties p ON p.id=d.party_id WHERE d.kind='sale' AND NOT EXISTS (SELECT 1 FROM tax_invoices t WHERE t.doc_id=d.id) ORDER BY d.id DESC LIMIT 50", ()),
]

for name, sql, params in queries:
    t1 = time.perf_counter()
    for _ in range(5):
        db.execute(sql, params).fetchall()
    avg_ms = ((time.perf_counter() - t1) * 1000) / 5.0
    plan = " | ".join(r[3] for r in db.execute("EXPLAIN QUERY PLAN " + sql, params).fetchall())
    flag = "  [FULL SCAN!]" if "SCAN " in plan and "LIMIT 12" not in plan else ""
    print(f"{name:28s}: {avg_ms:6.2f} ms{flag}")
    if avg_ms > 1.0 or "SCAN " in plan:
        print(f"   PLAN: {plan}")
