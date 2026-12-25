# تست مهاجرت v1→v5 و جریان حسابداری تولیدی (بدون سرور، مستقیم با sqlite3)
import os, sqlite3, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def read(p): return open(os.path.join(ROOT, 'src', p), encoding='utf-8').read()

db = sqlite3.connect(':memory:')
db.executescript(read('schema.sql'))          # v1
db.executescript(read('schema2.sql'))         # v2
db.executescript(read('schema3.sql'))         # v3
db.executescript(read('schema4.sql'))         # v4
db.execute("PRAGMA user_version=4")
db.commit()
# مهاجرت ۵ (lib.rs بعد از اجرای فایل، user_version را به ۵ می\u200cرساند)
db.executescript(read('schema5.sql'))
db.execute('PRAGMA user_version=5')
db.commit()

fails = []
def check(name, cond, extra=''):
    print(('PASS ' if cond else 'FAIL ') + name, extra)
    if not cond: fails.append(name)

check('v5 user_version', db.execute('PRAGMA user_version').fetchone()[0] == 5)
db.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1405','1405/01/01','1405/12/30')")
yid = db.execute('SELECT id FROM fiscal_years').fetchone()[0]
check('prod_order kind allowed',
      db.execute("INSERT INTO documents(kind,year_id,date,total) VALUES('prod_order',?,'1405/01/01',0)", (yid,)).rowcount == 1)
db.execute("DELETE FROM documents WHERE kind='prod_order'")
for code in ('1303','1304','1306','8112','8113','8114','8115'):
    check('account '+code, db.execute("SELECT 1 FROM accounts WHERE code=?", (code,)).fetchone() is not None)
check('biz_type seed', db.execute("SELECT value FROM settings WHERE key='biz_type'").fetchone()[0] == 'trade')
# جداول تولید
for t in ('boms','bom_lines','prod_orders','prod_issues','prod_costs','prod_receipts','prod_order_cost'):
    check('table '+t, db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (t,)).fetchone() is not None)

# --- جریان کامل: خرید مواد → BOM → سفارش → مصرف → هزینه → دریافت → فروش ---
db.execute("INSERT INTO warehouses(name) VALUES('انبار اصلی')")
wh = db.execute('SELECT id FROM warehouses').fetchone()[0]
db.execute("INSERT INTO parties(code,name,type) VALUES('1','مشتری','customer')")
pid = db.execute('SELECT id FROM parties').fetchone()[0]
db.execute("INSERT INTO products(name,code,unit,buy_price,sell_price) VALUES('پودر','M1','kg',1000,1500)")
db.execute("INSERT INTO products(name,code,unit,buy_price,sell_price) VALUES('محصول','P1','عدد',0,10000)")
m1 = db.execute("SELECT id FROM products WHERE code='M1'").fetchone()[0]
p1 = db.execute("SELECT id FROM products WHERE code='P1'").fetchone()[0]
def ins(sql, args=()): db.execute(sql, args); return db.execute('SELECT last_insert_rowid()').fetchone()[0]
# BOM: 2_unit ماده per محصول
bid = ins("INSERT INTO boms(product_id,name,version,status) VALUES(?,?,?,?)", (p1,'فرمول','1','active'))
db.execute("INSERT INTO bom_lines(bom_id,component_id,qty) VALUES(?,?,?)", (bid,m1,2))
oid = ins("INSERT INTO prod_orders(no,product_id,qty,status,year_id,date,bom_id) VALUES(1,?,?,'open',?,'1405/01/10',?)", (p1,10,yid,bid))
# خرید ۱۰۰ کیلو مواد → ۱۳۰۶ (سند + حرکت انبار)
vid = ins("INSERT INTO vouchers(year_id,date,kind) VALUES(?,'1405/01/02','buy')", (yid,))
a1306 = db.execute("SELECT id FROM accounts WHERE code='1306'").fetchone()[0]
a3101 = db.execute("SELECT id FROM accounts WHERE code='3101'").fetchone()[0]
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit,party_id) VALUES(?,?,100000,0,NULL)", (vid,a1306))
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit,party_id) VALUES(?,?,0,100000,?)", (vid,a3101,pid))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (vid,))
d = ins("INSERT INTO documents(kind,year_id,date,warehouse_id,total,voucher_id) VALUES('buy',?,'1405/01/02',?,100000,?)", (yid,wh,vid))
db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/02',100,100000)", (d,m1,wh))
db.commit()
# مصرف ۲۰ کیلو مواد (بهای واحد ۱۰۰۰) → ۱۳۰۳
cost = 20000
v2 = ins("INSERT INTO vouchers(year_id,date,kind) VALUES(?,'1405/01/10','prod_order')", (yid,))
a1303 = db.execute("SELECT id FROM accounts WHERE code='1303'").fetchone()[0]
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,?,0)", (v2,a1303,cost))
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,0,?)", (v2,a1306,cost))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (v2,))
d2 = ins("INSERT INTO documents(kind,year_id,date,warehouse_id,total,voucher_id) VALUES('prod_order',?,'1405/01/10',?,?,?)", (yid,wh,cost,v2))
db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/10',-20,-20000)", (d2,m1,wh))
db.execute("INSERT INTO prod_issues(order_id,doc_id,component_id,warehouse_id,qty,amount,kind) VALUES(?,?,?,?,20,?,'issue')", (oid,d2,m1,wh,cost))
db.commit()
# دستمزد ۵۰۰۰
v3 = ins("INSERT INTO vouchers(year_id,date,kind) VALUES(?,'1405/01/11','prod_order')", (yid,))
a8113 = db.execute("SELECT id FROM accounts WHERE code='8113'").fetchone()[0]
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,5000,0)", (v3,a1303))
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,0,5000)", (v3,a8113))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (v3,))
d3 = ins("INSERT INTO documents(kind,year_id,date,total,voucher_id) VALUES('prod_order',?,'1405/01/11',5000,?)", (yid,v3))
db.execute("INSERT INTO prod_costs(order_id,doc_id,account_id,amount,date,kind) VALUES(?,?,?,5000,'1405/01/11','labor')", (oid,d3,a8113))
db.commit()
# بررسی rollup
roll = db.execute('SELECT material,labor,total FROM prod_order_cost WHERE order_id=?', (oid,)).fetchone()
check('rollup material=20000', roll[0] == 20000, roll)
check('rollup labor=5000', roll[1] == 5000, roll)
# دریافت ۱۰ محصول: WIP=25000 → واحد ۲۵۰۰
v4 = ins("INSERT INTO vouchers(year_id,date,kind) VALUES(?,'1405/01/12','prod_order')", (yid,))
a1304 = db.execute("SELECT id FROM accounts WHERE code='1304'").fetchone()[0]
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,25000,0)", (v4,a1304))
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,0,25000)", (v4,a1303))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (v4,))
d4 = ins("INSERT INTO documents(kind,year_id,date,warehouse_id,total,voucher_id) VALUES('prod_order',?,'1405/01/12',?,25000,?)", (yid,wh,v4))
db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/12',10,25000)", (d4,p1,wh))
db.execute("INSERT INTO prod_receipts(order_id,doc_id,qty,amount,warehouse_id) VALUES(?,?,10,25000,?)", (oid,d4,wh))
db.commit()
b = db.execute('SELECT qty,value FROM stock_bal WHERE product_id=?', (p1,)).fetchone()
check('1304 stock = 10 @ 25000', b == (10,25000), b)
rm = db.execute('SELECT qty,value FROM stock_bal WHERE product_id=?', (m1,)).fetchone()
check('material stock 80 @ 80000', rm == (80,80000), rm)
# فروش ۲ محصول: بهای تمام شده = ۲×۲۵۰۰ = ۵۰۰۰
v5 = ins("INSERT INTO vouchers(year_id,date,kind) VALUES(?,'1405/01/13','sale')", (yid,))
a7101 = db.execute("SELECT id FROM accounts WHERE code='7101'").fetchone()[0]
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,5000,0)", (v5,a7101))
db.execute("INSERT INTO voucher_lines(voucher_id,account_id,debit,credit) VALUES(?,?,0,5000)", (v5,a1304))
db.execute("UPDATE vouchers SET status='posted' WHERE id=?", (v5,))
d5 = ins("INSERT INTO documents(kind,year_id,date,total,voucher_id) VALUES('sale',?,'1405/01/13',5000,?)", (yid,v5))
db.execute("INSERT INTO stock_moves(doc_id,product_id,warehouse_id,date,qty,value) VALUES(?,?,?,'1405/01/13',-2,-5000)", (d5,p1,wh))
db.commit()
b2 = db.execute('SELECT qty,value FROM stock_bal WHERE product_id=?', (p1,)).fetchone()
check('after sale stock 8 @ 20000 (weighted avg)', b2 == (8,20000), b2)
bal = db.execute("SELECT SUM(debit)-SUM(credit) FROM voucher_lines WHERE voucher_id=?", (v5,)).fetchone()[0]
check('sale voucher balanced', bal == 0, bal)
check('no fk violations', db.execute('PRAGMA foreign_key_check').fetchall() == [])
print('\n%d failure(s)' % len(fails))
sys.exit(1 if fails else 0)
