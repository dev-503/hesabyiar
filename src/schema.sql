-- حساب‌یار بازرگانی — اسکیمای SQLite
-- اصول: مبالغ = ریال (عدد صحیح)، تاریخ = شمسی 'YYYY/MM/DD' (ترتیب الفبایی = ترتیب زمانی)
-- سند حسابداری فقط وقتی «قطعی» می‌شود که تراز باشد؛ سند قطعی تغییرناپذیر است مگر با برگشت به موقت.
-- جدول‌های خلاصه (bal_summary, stock_bal) با تریگر نگه‌داری می‌شوند تا گزارش‌ها Scan کامل نکنند.

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;

CREATE TABLE fiscal_years (
  id         INTEGER PRIMARY KEY,
  title      TEXT NOT NULL UNIQUE,
  start_date TEXT NOT NULL CHECK (start_date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  end_date   TEXT NOT NULL CHECK (end_date   GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  closed     INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0,1)),
  CHECK (start_date < end_date)
);

-- سرفصل حساب: سطح ۱ = گروه (۱ رقم)، ۲ = کل (۲ رقم)، ۳ = معین (۴ رقم). ثبت سند فقط روی معین.
CREATE TABLE accounts (
  id          INTEGER PRIMARY KEY,
  code        TEXT NOT NULL UNIQUE,
  name        TEXT NOT NULL,
  level       INTEGER NOT NULL CHECK (level IN (1,2,3)),
  parent_id   INTEGER REFERENCES accounts(id),
  nature      TEXT NOT NULL CHECK (nature IN ('D','C')),         -- ماهیت: بدهکار/بستانکار
  kind        TEXT NOT NULL CHECK (kind IN ('asset','liability','equity','revenue','cost','expense','temp')),
  detail_type TEXT CHECK (detail_type IN ('party','bank')),      -- تفصیلی الزامی
  stmt        INTEGER NOT NULL DEFAULT 0,                        -- در صورت‌حساب طرف‌حساب بیاید
  is_system   INTEGER NOT NULL DEFAULT 0,
  active      INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX ix_accounts_parent ON accounts(parent_id);

CREATE TABLE parties (
  id           INTEGER PRIMARY KEY,
  code         TEXT NOT NULL UNIQUE,
  name         TEXT NOT NULL,
  type         TEXT NOT NULL DEFAULT 'customer' CHECK (type IN ('customer','supplier','both')),
  national_id  TEXT, economic_code TEXT, phone TEXT, mobile TEXT, address TEXT, postal_code TEXT,
  credit_limit INTEGER NOT NULL DEFAULT 0,
  note         TEXT,
  active       INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX ix_parties_name ON parties(name);
CREATE INDEX ix_parties_mobile ON parties(mobile) WHERE mobile IS NOT NULL;

CREATE TABLE products (
  id         INTEGER PRIMARY KEY,
  code       TEXT NOT NULL UNIQUE,
  name       TEXT NOT NULL,
  barcode    TEXT,
  unit       TEXT NOT NULL DEFAULT 'عدد',
  category   TEXT,
  buy_price  INTEGER NOT NULL DEFAULT 0,
  sell_price INTEGER NOT NULL DEFAULT 0,
  min_stock  REAL NOT NULL DEFAULT 0,
  vat_exempt INTEGER NOT NULL DEFAULT 0,
  note       TEXT,
  active     INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX ix_products_name ON products(name);
CREATE INDEX ix_products_barcode ON products(barcode) WHERE barcode IS NOT NULL;
CREATE INDEX ix_products_cat ON products(category);

CREATE TABLE warehouses (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, address TEXT, active INTEGER NOT NULL DEFAULT 1
);

-- صندوق‌ها، تنخواه‌ها، حساب‌های بانکی و پوزها (تفصیلی حساب‌های گروه ۱۱)
CREATE TABLE treasuries (
  id         INTEGER PRIMARY KEY,
  title      TEXT NOT NULL UNIQUE,
  kind       TEXT NOT NULL CHECK (kind IN ('cash','petty','bank','pos')),
  bank_name  TEXT, account_no TEXT, sheba TEXT, card_no TEXT,
  gl_account_id INTEGER NOT NULL REFERENCES accounts(id),
  active     INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE vouchers (
  id          INTEGER PRIMARY KEY,
  year_id     INTEGER NOT NULL REFERENCES fiscal_years(id),
  no          INTEGER,
  date        TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  kind        TEXT NOT NULL DEFAULT 'manual',
  description TEXT,
  status      TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','posted')),
  src_id      INTEGER,
  created_by  TEXT,
  created_at  TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (year_id, no)
);
CREATE INDEX ix_vouchers_year_date ON vouchers(year_id, date);
CREATE INDEX ix_vouchers_src ON vouchers(kind, src_id);

CREATE TABLE voucher_lines (
  id          INTEGER PRIMARY KEY,
  voucher_id  INTEGER NOT NULL REFERENCES vouchers(id) ON DELETE RESTRICT,
  row_no      INTEGER NOT NULL DEFAULT 0,
  account_id  INTEGER NOT NULL REFERENCES accounts(id),
  party_id    INTEGER REFERENCES parties(id),
  bank_id     INTEGER REFERENCES treasuries(id),
  debit       INTEGER NOT NULL DEFAULT 0,
  credit      INTEGER NOT NULL DEFAULT 0,
  description TEXT,
  date        TEXT,       -- کپی از سند (با تریگر) برای ایندکس دفتر کل
  year_id     INTEGER,
  CHECK (debit >= 0 AND credit >= 0 AND NOT (debit > 0 AND credit > 0) AND (debit > 0 OR credit > 0))
);
CREATE INDEX ix_vl_voucher ON voucher_lines(voucher_id);
CREATE INDEX ix_vl_account_date ON voucher_lines(account_id, date);
CREATE INDEX ix_vl_year_acc ON voucher_lines(year_id, account_id, date);
CREATE INDEX ix_vl_party_account ON voucher_lines(party_id, account_id, date) WHERE party_id IS NOT NULL;
CREATE INDEX ix_vl_bank ON voucher_lines(bank_id, date) WHERE bank_id IS NOT NULL;

-- خلاصه مانده سال مالی: (سال، حساب، طرف‌حساب، خزانه) — ۰ یعنی ندارد
CREATE TABLE bal_summary (
  year_id INTEGER NOT NULL, account_id INTEGER NOT NULL,
  party_id INTEGER NOT NULL DEFAULT 0, bank_id INTEGER NOT NULL DEFAULT 0,
  debit INTEGER NOT NULL DEFAULT 0, credit INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (year_id, account_id, party_id, bank_id)
) WITHOUT ROWID;
CREATE INDEX ix_bs_party ON bal_summary(party_id, account_id) WHERE party_id <> 0;

-- اسناد کاری: فاکتورها، دریافت/پرداخت، هزینه، انتقال، تعدیل موجودی
-- kind: sale buy sret bret rc py ex ftr(انتقال وجه) wtr(انتقال بین انبارها) adj(تعدیل/موجودی اول دوره)
CREATE TABLE documents (
  id           INTEGER PRIMARY KEY,
  kind         TEXT NOT NULL CHECK (kind IN ('sale','buy','sret','bret','rc','py','ex','ftr','wtr','adj')),
  year_id      INTEGER NOT NULL REFERENCES fiscal_years(id),
  no           INTEGER,
  date         TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  party_id     INTEGER REFERENCES parties(id),
  warehouse_id INTEGER REFERENCES warehouses(id),
  to_warehouse_id INTEGER REFERENCES warehouses(id),
  account_id   INTEGER REFERENCES accounts(id),   -- حساب هزینه / حساب مقابل
  treasury_id  INTEGER REFERENCES treasuries(id), -- مبدأ/مقصد برای انتقال و هزینه نقدی
  subtotal     INTEGER NOT NULL DEFAULT 0,
  discount     INTEGER NOT NULL DEFAULT 0,
  vat          INTEGER NOT NULL DEFAULT 0,
  extra        INTEGER NOT NULL DEFAULT 0,        -- حمل/گمرک (به بهای کالا اضافه می‌شود)
  total        INTEGER NOT NULL DEFAULT 0,
  due_date     TEXT,
  ref          TEXT,
  description  TEXT,
  voucher_id   INTEGER REFERENCES vouchers(id),
  created_by   TEXT,
  created_at   TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (year_id, kind, no)
);
CREATE INDEX ix_docs_kind_date ON documents(kind, date);
CREATE INDEX ix_docs_party_date ON documents(party_id, date) WHERE party_id IS NOT NULL;
CREATE INDEX ix_docs_due ON documents(due_date, kind) WHERE due_date IS NOT NULL;
CREATE INDEX ix_docs_voucher ON documents(voucher_id);

CREATE TABLE doc_lines (
  id         INTEGER PRIMARY KEY,
  doc_id     INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  row_no     INTEGER NOT NULL DEFAULT 0,
  product_id INTEGER NOT NULL REFERENCES products(id),
  qty        REAL NOT NULL,
  unit_price INTEGER NOT NULL DEFAULT 0,
  discount   INTEGER NOT NULL DEFAULT 0,
  vat        INTEGER NOT NULL DEFAULT 0,
  amount     INTEGER NOT NULL DEFAULT 0,     -- qty*price - discount (بدون ارزش افزوده)
  cost       INTEGER NOT NULL DEFAULT 0,     -- بهای تمام‌شده ثبت‌شده (برای فروش/تعدیل)
  description TEXT,
  CHECK (qty <> 0)
);
CREATE INDEX ix_dl_doc ON doc_lines(doc_id);
CREATE INDEX ix_dl_product ON doc_lines(product_id);

-- ردیف‌های دریافت/پرداخت (نقد، کارت‌خوان، حواله، چک)
CREATE TABLE doc_pay (
  id        INTEGER PRIMARY KEY,
  doc_id    INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  method    TEXT NOT NULL CHECK (method IN ('cash','pos','transfer','cheque')),
  treasury_id INTEGER REFERENCES treasuries(id),
  cheque_id INTEGER REFERENCES cheques(id),
  amount    INTEGER NOT NULL CHECK (amount > 0),
  ref       TEXT
);
CREATE INDEX ix_dp_doc ON doc_pay(doc_id);
CREATE INDEX ix_dp_cheque ON doc_pay(cheque_id) WHERE cheque_id IS NOT NULL;

-- چک‌ها: in = دریافتی، out = پرداختی
-- وضعیت in: held(نزد صندوق) collected(وصول) bounced(برگشتی) endorsed(خرج‌شده)
-- وضعیت out: issued(صادره) cleared(پاس‌شده) cancelled(ابطال)
CREATE TABLE cheques (
  id         INTEGER PRIMARY KEY,
  direction  TEXT NOT NULL CHECK (direction IN ('in','out')),
  no         TEXT NOT NULL,
  sayad      TEXT,
  bank_name  TEXT NOT NULL DEFAULT '',
  branch     TEXT,
  owner      TEXT,
  party_id   INTEGER REFERENCES parties(id),
  treasury_id INTEGER REFERENCES treasuries(id),   -- حساب بانکی مقصد وصول / حساب صادرکننده
  amount     INTEGER NOT NULL CHECK (amount > 0),
  issue_date TEXT,
  due_date   TEXT NOT NULL CHECK (due_date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  status     TEXT NOT NULL CHECK (status IN ('held','collected','bounced','endorsed','issued','cleared','cancelled')),
  status_date TEXT,
  endorsed_to INTEGER REFERENCES parties(id),
  note       TEXT,
  UNIQUE (direction, bank_name, no)
);
CREATE INDEX ix_ch_status_due ON cheques(status, due_date);
CREATE INDEX ix_ch_dir_status_due ON cheques(direction, status, due_date);
CREATE INDEX ix_ch_party ON cheques(party_id, status);

CREATE TABLE stock_moves (
  id           INTEGER PRIMARY KEY,
  doc_id       INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  product_id   INTEGER NOT NULL REFERENCES products(id),
  warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
  date         TEXT NOT NULL,
  qty          REAL NOT NULL,       -- ورودی +، خروجی −
  value        INTEGER NOT NULL,    -- ارزش ریالی هم‌علامت با qty
  CHECK (qty <> 0)
);
CREATE INDEX ix_sm_product_wh_date ON stock_moves(product_id, warehouse_id, date);
CREATE INDEX ix_sm_doc ON stock_moves(doc_id);
CREATE INDEX ix_sm_date ON stock_moves(date);

CREATE TABLE stock_bal (
  product_id INTEGER NOT NULL, warehouse_id INTEGER NOT NULL,
  qty REAL NOT NULL DEFAULT 0, value INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, warehouse_id)
) WITHOUT ROWID;

CREATE TABLE audit_log (
  id INTEGER PRIMARY KEY, at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  user TEXT, action TEXT, detail TEXT
);
CREATE INDEX ix_audit_at ON audit_log(at);

-- ============================ ویوهای گزارشی ============================
CREATE VIEW v_gl AS
SELECT l.id, l.voucher_id, v.no AS vno, v.date, v.year_id, v.kind AS vkind, v.description AS vdesc,
       l.row_no, l.account_id, a.code AS acode, a.name AS aname, l.party_id, l.bank_id,
       l.debit, l.credit, l.description
FROM voucher_lines l
JOIN vouchers v ON v.id = l.voucher_id AND v.status = 'posted'
JOIN accounts a ON a.id = l.account_id;

-- ============================ تریگرها: قفل دوره و سال مالی ============================
CREATE TRIGGER trg_v_ins_chk BEFORE INSERT ON vouchers BEGIN
  SELECT RAISE(ABORT,'تاریخ سند خارج از سال مالی انتخابی است')
   WHERE NOT EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=NEW.year_id AND NEW.date BETWEEN f.start_date AND f.end_date);
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE NEW.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=NEW.year_id AND f.closed=1) AND NEW.kind <> 'cl';
END;
CREATE TRIGGER trg_v_ins_no AFTER INSERT ON vouchers WHEN NEW.no IS NULL BEGIN
  UPDATE vouchers SET no=(SELECT COALESCE(MAX(no),0)+1 FROM vouchers WHERE year_id=NEW.year_id) WHERE id=NEW.id;
END;
CREATE TRIGGER trg_v_upd_chk BEFORE UPDATE ON vouchers BEGIN
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE (OLD.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
          OR NEW.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),''))
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=OLD.year_id AND f.closed=1);
  SELECT RAISE(ABORT,'تاریخ سند خارج از سال مالی انتخابی است')
   WHERE NOT EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=NEW.year_id AND NEW.date BETWEEN f.start_date AND f.end_date);
  SELECT RAISE(ABORT,'سند قطعی قابل ویرایش نیست؛ ابتدا آن را به موقت برگردانید')
   WHERE OLD.status='posted' AND NEW.status='posted';
END;
CREATE TRIGGER trg_v_post_chk BEFORE UPDATE OF status ON vouchers WHEN NEW.status='posted' AND OLD.status='draft' BEGIN
  SELECT RAISE(ABORT,'سند بدون ردیف قابل قطعی شدن نیست')
   WHERE NOT EXISTS (SELECT 1 FROM voucher_lines WHERE voucher_id=NEW.id);
  SELECT RAISE(ABORT,'سند تراز نیست (جمع بدهکار ≠ جمع بستانکار)')
   WHERE (SELECT SUM(debit) FROM voucher_lines WHERE voucher_id=NEW.id) <> (SELECT SUM(credit) FROM voucher_lines WHERE voucher_id=NEW.id);
END;
CREATE TRIGGER trg_v_del_chk BEFORE DELETE ON vouchers BEGIN
  SELECT RAISE(ABORT,'سند قطعی قابل حذف نیست')  WHERE OLD.status='posted';
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE OLD.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=OLD.year_id AND f.closed=1);
END;
CREATE TRIGGER trg_v_date_sync AFTER UPDATE OF date, year_id ON vouchers BEGIN
  UPDATE voucher_lines SET date=NEW.date, year_id=NEW.year_id WHERE voucher_id=NEW.id;
END;
-- نگه‌داری خلاصه مانده هنگام قطعی/موقت شدن
CREATE TRIGGER trg_v_post_sum AFTER UPDATE OF status ON vouchers WHEN NEW.status='posted' AND OLD.status='draft' BEGIN
  INSERT INTO bal_summary(year_id,account_id,party_id,bank_id,debit,credit)
  SELECT NEW.year_id, account_id, COALESCE(party_id,0), COALESCE(bank_id,0), SUM(debit), SUM(credit)
  FROM voucher_lines WHERE voucher_id=NEW.id GROUP BY account_id, COALESCE(party_id,0), COALESCE(bank_id,0)
  ON CONFLICT(year_id,account_id,party_id,bank_id) DO UPDATE SET debit=debit+excluded.debit, credit=credit+excluded.credit;
END;
CREATE TRIGGER trg_v_unpost_sum AFTER UPDATE OF status ON vouchers WHEN NEW.status='draft' AND OLD.status='posted' BEGIN
  INSERT INTO bal_summary(year_id,account_id,party_id,bank_id,debit,credit)
  SELECT OLD.year_id, account_id, COALESCE(party_id,0), COALESCE(bank_id,0), -SUM(debit), -SUM(credit)
  FROM voucher_lines WHERE voucher_id=OLD.id GROUP BY account_id, COALESCE(party_id,0), COALESCE(bank_id,0)
  ON CONFLICT(year_id,account_id,party_id,bank_id) DO UPDATE SET debit=debit+excluded.debit, credit=credit+excluded.credit;
END;

-- ============================ تریگرها: ردیف‌های سند ============================
CREATE TRIGGER trg_vl_ins BEFORE INSERT ON voucher_lines BEGIN
  SELECT RAISE(ABORT,'ردیف فقط به سند موقت اضافه می‌شود')
   WHERE COALESCE((SELECT status FROM vouchers WHERE id=NEW.voucher_id),'x') <> 'draft';
  SELECT RAISE(ABORT,'ثبت سند فقط روی حساب معین مجاز است')
   WHERE COALESCE((SELECT level FROM accounts WHERE id=NEW.account_id),0) <> 3;
  SELECT RAISE(ABORT,'حساب غیرفعال است')
   WHERE (SELECT active FROM accounts WHERE id=NEW.account_id) = 0;
  SELECT RAISE(ABORT,'برای این حساب انتخاب طرف‌حساب (تفصیلی) الزامی است')
   WHERE (SELECT detail_type FROM accounts WHERE id=NEW.account_id)='party' AND NEW.party_id IS NULL;
  SELECT RAISE(ABORT,'برای این حساب انتخاب صندوق/بانک (تفصیلی) الزامی است')
   WHERE (SELECT detail_type FROM accounts WHERE id=NEW.account_id)='bank' AND NEW.bank_id IS NULL;
  SELECT RAISE(ABORT,'این حساب تفصیلی ندارد')
   WHERE (SELECT detail_type FROM accounts WHERE id=NEW.account_id) IS NULL AND (NEW.party_id IS NOT NULL OR NEW.bank_id IS NOT NULL);
  SELECT RAISE(ABORT,'تفصیلی نامتناسب با نوع حساب')
   WHERE ((SELECT detail_type FROM accounts WHERE id=NEW.account_id)='party' AND NEW.bank_id IS NOT NULL)
      OR ((SELECT detail_type FROM accounts WHERE id=NEW.account_id)='bank' AND NEW.party_id IS NOT NULL);
END;
CREATE TRIGGER trg_vl_ins_date AFTER INSERT ON voucher_lines BEGIN
  UPDATE voucher_lines SET date=(SELECT date FROM vouchers WHERE id=NEW.voucher_id),
                           year_id=(SELECT year_id FROM vouchers WHERE id=NEW.voucher_id) WHERE id=NEW.id;
END;
CREATE TRIGGER trg_vl_upd BEFORE UPDATE ON voucher_lines BEGIN
  SELECT RAISE(ABORT,'ردیف سند قطعی قابل ویرایش نیست')
   WHERE (SELECT status FROM vouchers WHERE id=OLD.voucher_id) <> 'draft' AND NEW.date IS OLD.date;
END;
CREATE TRIGGER trg_vl_del BEFORE DELETE ON voucher_lines BEGIN
  SELECT RAISE(ABORT,'ردیف سند قطعی قابل حذف نیست')
   WHERE (SELECT status FROM vouchers WHERE id=OLD.voucher_id) <> 'draft';
END;

-- ============================ تریگرها: اسناد کاری و موجودی ============================
CREATE TRIGGER trg_d_ins BEFORE INSERT ON documents BEGIN
  SELECT RAISE(ABORT,'تاریخ سند خارج از سال مالی است')
   WHERE NOT EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=NEW.year_id AND NEW.date BETWEEN f.start_date AND f.end_date);
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE NEW.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=NEW.year_id AND f.closed=1);
END;
CREATE TRIGGER trg_d_ins_no AFTER INSERT ON documents WHEN NEW.no IS NULL BEGIN
  UPDATE documents SET no=(SELECT COALESCE(MAX(no),0)+1 FROM documents WHERE year_id=NEW.year_id AND kind=NEW.kind) WHERE id=NEW.id;
END;
CREATE TRIGGER trg_d_upd BEFORE UPDATE ON documents BEGIN
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE (OLD.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
          OR NEW.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),''))
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=OLD.year_id AND f.closed=1);
END;
CREATE TRIGGER trg_d_del BEFORE DELETE ON documents BEGIN
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE OLD.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'سال مالی بسته شده است')
   WHERE EXISTS (SELECT 1 FROM fiscal_years f WHERE f.id=OLD.year_id AND f.closed=1);
END;

CREATE TRIGGER trg_sm_ins BEFORE INSERT ON stock_moves BEGIN
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE NEW.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
  SELECT RAISE(ABORT,'موجودی کالا کافی نیست')
   WHERE NEW.qty < 0
     AND COALESCE((SELECT value FROM settings WHERE key='allow_negative_stock'),'0') <> '1'
     AND COALESCE((SELECT qty FROM stock_bal WHERE product_id=NEW.product_id AND warehouse_id=NEW.warehouse_id),0) + NEW.qty < -0.000001;
END;
CREATE TRIGGER trg_sm_ins_sum AFTER INSERT ON stock_moves BEGIN
  INSERT INTO stock_bal(product_id,warehouse_id,qty,value) VALUES (NEW.product_id,NEW.warehouse_id,NEW.qty,NEW.value)
  ON CONFLICT(product_id,warehouse_id) DO UPDATE SET qty=qty+excluded.qty, value=value+excluded.value;
END;
CREATE TRIGGER trg_sm_upd BEFORE UPDATE ON stock_moves BEGIN
  SELECT RAISE(ABORT,'ردیف حرکت انبار قابل ویرایش نیست؛ سند را ویرایش کنید');
END;
CREATE TRIGGER trg_sm_del BEFORE DELETE ON stock_moves BEGIN
  SELECT RAISE(ABORT,'این دوره قفل شده است')
   WHERE OLD.date <= COALESCE((SELECT value FROM settings WHERE key='lock_date'),'')
     AND COALESCE((SELECT value FROM settings WHERE key='lock_date'),'') <> '';
END;
CREATE TRIGGER trg_sm_del_sum AFTER DELETE ON stock_moves BEGIN
  UPDATE stock_bal SET qty=qty-OLD.qty, value=value-OLD.value WHERE product_id=OLD.product_id AND warehouse_id=OLD.warehouse_id;
  SELECT RAISE(ABORT,'حذف این حرکت، موجودی را منفی می‌کند (کالا پیش‌تر خارج شده است)')
   WHERE OLD.qty > 0 AND COALESCE((SELECT value FROM settings WHERE key='allow_negative_stock'),'0') <> '1'
     AND (SELECT qty FROM stock_bal WHERE product_id=OLD.product_id AND warehouse_id=OLD.warehouse_id) < -0.000001;
END;

-- ============================ داده اولیه ============================
INSERT INTO settings(key,value) VALUES
 ('company_name',''),('company_eco',''),('company_nid',''),('company_phone',''),('company_addr',''),('company_postal',''),
 ('vat_rate','10'),('unit','rial'),('allow_negative_stock','0'),('lock_date',''),('invoice_note','');

-- کدینگ حساب‌ها: گروه(۱) ← کل(۲) ← معین(۴)
INSERT INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
-- ۱ دارایی‌های جاری
('1','دارایی‌های جاری',1,'D','asset',NULL,0,1),
('11','موجودی نقد و بانک',2,'D','asset',NULL,0,1),
('1101','صندوق',3,'D','asset','bank',0,1),
('1102','بانک‌ها',3,'D','asset','bank',0,1),
('1103','تنخواه‌گردان',3,'D','asset','bank',0,1),
('12','حساب‌ها و اسناد دریافتنی',2,'D','asset',NULL,0,1),
('1201','حساب‌های دریافتنی تجاری (مشتریان)',3,'D','asset','party',1,1),
('1202','اسناد دریافتنی (چک‌های دریافتی)',3,'D','asset','party',0,1),
('1203','مساعده و علی‌الحساب پرداختی',3,'D','asset','party',1,1),
('1204','سایر حساب‌های دریافتنی',3,'D','asset','party',1,1),
('13','موجودی کالا',2,'D','asset',NULL,0,1),
('1301','موجودی کالای بازرگانی',3,'D','asset',NULL,0,1),
('1302','کالای در راه',3,'D','asset',NULL,0,1),
('14','پیش‌پرداخت‌ها و مالیات',2,'D','asset',NULL,0,1),
('1401','مالیات و عوارض ارزش افزوده خرید',3,'D','asset',NULL,0,1),
('1402','پیش‌پرداخت خرید',3,'D','asset','party',1,1),
('1403','پیش‌پرداخت هزینه‌ها',3,'D','asset',NULL,0,0),
-- ۲ دارایی‌های غیرجاری
('2','دارایی‌های غیرجاری',1,'D','asset',NULL,0,1),
('21','دارایی‌های ثابت مشهود',2,'D','asset',NULL,0,1),
('2101','اثاثیه و منصوبات',3,'D','asset',NULL,0,0),
('2102','وسایل نقلیه',3,'D','asset',NULL,0,0),
('2103','ماشین‌آلات و تجهیزات',3,'D','asset',NULL,0,0),
('2104','ساختمان',3,'D','asset',NULL,0,0),
('2105','استهلاک انباشته',3,'C','asset',NULL,0,0),
-- ۳ بدهی‌های جاری
('3','بدهی‌های جاری',1,'C','liability',NULL,0,1),
('31','حساب‌ها و اسناد پرداختنی',2,'C','liability',NULL,0,1),
('3101','حساب‌های پرداختنی تجاری (تأمین‌کنندگان)',3,'C','liability','party',1,1),
('3102','اسناد پرداختنی (چک‌های پرداختی)',3,'C','liability','party',0,1),
('3103','مالیات بر ارزش افزوده فروش',3,'C','liability',NULL,0,1),
('3104','پیش‌دریافت از مشتریان',3,'C','liability','party',1,1),
('3105','حقوق و دستمزد پرداختنی',3,'C','liability',NULL,0,0),
('3106','مالیات‌ها و عوارض پرداختنی',3,'C','liability',NULL,0,0),
('3107','سایر حساب‌های پرداختنی',3,'C','liability','party',1,1),
('3108','تسهیلات مالی کوتاه‌مدت',3,'C','liability',NULL,0,0),
-- ۴ بدهی‌های غیرجاری
('4','بدهی‌های غیرجاری',1,'C','liability',NULL,0,1),
('41','بدهی‌های بلندمدت',2,'C','liability',NULL,0,1),
('4101','تسهیلات مالی بلندمدت',3,'C','liability',NULL,0,0),
-- ۵ حقوق صاحبان سرمایه
('5','حقوق صاحبان سرمایه',1,'C','equity',NULL,0,1),
('51','سرمایه و اندوخته',2,'C','equity',NULL,0,1),
('5101','سرمایه',3,'C','equity',NULL,0,1),
('5102','اندوخته قانونی',3,'C','equity',NULL,0,0),
('5103','سود (زیان) انباشته',3,'C','equity',NULL,0,1),
('5104','جاری شرکا / برداشت',3,'D','equity','party',0,0),
-- ۶ درآمد
('6','درآمدها',1,'C','revenue',NULL,0,1),
('61','درآمد عملیاتی',2,'C','revenue',NULL,0,1),
('6101','فروش کالا',3,'C','revenue',NULL,0,1),
('6102','برگشت از فروش و تخفیفات',3,'D','revenue',NULL,0,1),
('62','سایر درآمدها',2,'C','revenue',NULL,0,1),
('6201','درآمد متفرقه',3,'C','revenue',NULL,0,0),
('6202','اضافات انبار',3,'C','revenue',NULL,0,1),
('6203','سود تسعیر و تخفیفات نقدی دریافتی',3,'C','revenue',NULL,0,0),
-- ۷ بهای تمام شده
('7','بهای تمام‌شده کالای فروش‌رفته',1,'D','cost',NULL,0,1),
('71','بهای تمام‌شده',2,'D','cost',NULL,0,1),
('7101','بهای تمام‌شده کالای فروش‌رفته',3,'D','cost',NULL,0,1),
('7102','برگشت از خرید و تخفیفات خرید',3,'C','cost',NULL,0,1),
-- ۸ هزینه‌ها
('8','هزینه‌های عملیاتی',1,'D','expense',NULL,0,1),
('81','هزینه‌های فروش، اداری و عمومی',2,'D','expense',NULL,0,1),
('8101','حقوق و دستمزد',3,'D','expense',NULL,0,0),
('8102','اجاره',3,'D','expense',NULL,0,0),
('8103','حمل و ارسال فروش',3,'D','expense',NULL,0,0),
('8104','تبلیغات و بازاریابی',3,'D','expense',NULL,0,0),
('8105','آب، برق، گاز و تلفن',3,'D','expense',NULL,0,0),
('8106','استهلاک',3,'D','expense',NULL,0,0),
('8107','تعمیر و نگهداری',3,'D','expense',NULL,0,0),
('8108','کسری و ضایعات انبار',3,'D','expense',NULL,0,1),
('8109','ملزومات و لوازم‌التحریر',3,'D','expense',NULL,0,0),
('8110','سایر هزینه‌ها',3,'D','expense',NULL,0,0),
('82','هزینه‌های مالی',2,'D','expense',NULL,0,1),
('8201','کارمزد و هزینه‌های بانکی',3,'D','expense',NULL,0,0),
('8202','بهره و سود تسهیلات',3,'D','expense',NULL,0,0),
('8203','تخفیفات نقدی پرداختی',3,'D','expense',NULL,0,0),
-- ۹ حساب‌های موقت
('9','حساب‌های موقت و افتتاحیه',1,'D','temp',NULL,0,1),
('91','حساب‌های بستن',2,'D','temp',NULL,0,1),
('9101','حساب افتتاحیه',3,'D','temp',NULL,0,1),
('9102','خلاصه حساب سود و زیان',3,'D','temp',NULL,0,1);

UPDATE accounts SET parent_id = (SELECT p.id FROM accounts p WHERE p.code = substr(accounts.code,1,1)) WHERE level = 2;
UPDATE accounts SET parent_id = (SELECT p.id FROM accounts p WHERE p.code = substr(accounts.code,1,2)) WHERE level = 3;

INSERT INTO warehouses(name) VALUES ('انبار مرکزی');
INSERT INTO treasuries(title,kind,gl_account_id) VALUES ('صندوق اصلی','cash',(SELECT id FROM accounts WHERE code='1101'));
