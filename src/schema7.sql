-- مهاجرت ۷: حسابداری هزینه — مراکز هزینه، معین تفصیلی، کارکرد/ماهیت، جذب نشده، ملزومات
-- idempotent: IF NOT EXISTS / OR IGNORE. بدون بازسازی جدول accounts.

-- ============ مراکز هزینه ============
CREATE TABLE IF NOT EXISTS cost_centers (
  id        INTEGER PRIMARY KEY,
  code      TEXT NOT NULL UNIQUE,
  name      TEXT NOT NULL,
  parent_id INTEGER REFERENCES cost_centers(id),
  kind      TEXT NOT NULL DEFAULT 'general' CHECK (kind IN ('production','admin','sales','service','general')),
  manager   TEXT,
  active    INTEGER NOT NULL DEFAULT 1,
  note      TEXT
);
CREATE INDEX IF NOT EXISTS ix_cc_parent ON cost_centers(parent_id);
CREATE INDEX IF NOT EXISTS ix_cc_kind ON cost_centers(kind, code);
INSERT OR IGNORE INTO cost_centers(code,name,kind) VALUES
 ('100','مرکز هزینه عمومی','general'),('110','تولید','production'),
 ('120','اداری و تشکیلات','admin'),('130','فروش و بازاریابی','sales');
UPDATE cost_centers SET parent_id=(SELECT p.id FROM cost_centers p WHERE p.code='100')
 WHERE code IN ('110','120','130') AND parent_id IS NULL;

-- ============ کارکرد / ماهیت هزینه ============
CREATE TABLE IF NOT EXISTS cost_functions (
  id        INTEGER PRIMARY KEY,
  code      TEXT NOT NULL UNIQUE,
  name      TEXT NOT NULL,
  axis      TEXT NOT NULL CHECK (axis IN ('function','nature')),
  parent_id INTEGER REFERENCES cost_functions(id),
  active    INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS ix_cf_axis ON cost_functions(axis, code);
INSERT OR IGNORE INTO cost_functions(code,name,axis) VALUES
 ('F1','تولید','function'),('F2','اداری و تشکیلات','function'),('F3','فروش و بازاریابی','function'),('F4','خدمات','function'),
 ('N1','حقوق و دستمزد','nature'),('N2','اجاره','nature'),('N3','آب، برق، گاز و تلفن','nature'),
 ('N4','استهلاک','nature'),('N5','تعمیر و نگهداری','nature'),('N6','ملزومات و مواد مصرفی','nature'),
 ('N7','حمل و نقل','nature'),('N8','سایر','nature');

-- ============ معین تفصیلی ============
CREATE TABLE IF NOT EXISTS subledgers (
  id         INTEGER PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts(id),
  code       TEXT NOT NULL,
  name       TEXT NOT NULL,
  kind       TEXT NOT NULL DEFAULT 'general' CHECK (kind IN ('general','party','bank','cost_center','project','employee','product')),
  ref_id     INTEGER,
  active     INTEGER NOT NULL DEFAULT 1,
  note       TEXT,
  UNIQUE (account_id, code)
);
CREATE INDEX IF NOT EXISTS ix_sub_account ON subledgers(account_id);

-- ============ ستون‌های اضافی روی حساب‌ها و اسناد ============
ALTER TABLE accounts      ADD COLUMN cost_center_id INTEGER REFERENCES cost_centers(id);
ALTER TABLE accounts      ADD COLUMN function_id    INTEGER REFERENCES cost_functions(id);
ALTER TABLE voucher_lines ADD COLUMN cost_center_id INTEGER REFERENCES cost_centers(id);
ALTER TABLE voucher_lines ADD COLUMN sub_id         INTEGER REFERENCES subledgers(id);
ALTER TABLE voucher_lines ADD COLUMN function_id    INTEGER REFERENCES cost_functions(id);
ALTER TABLE documents     ADD COLUMN cost_center_id INTEGER REFERENCES cost_centers(id);
ALTER TABLE documents     ADD COLUMN sub_id         INTEGER REFERENCES subledgers(id);
ALTER TABLE documents     ADD COLUMN function_id    INTEGER REFERENCES cost_functions(id);
CREATE INDEX IF NOT EXISTS ix_vl_cc_date ON voucher_lines(cost_center_id, date) WHERE cost_center_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_vl_fn_date ON voucher_lines(function_id, date) WHERE function_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_docs_cc ON documents(cost_center_id, date) WHERE cost_center_id IS NOT NULL;
CREATE TRIGGER IF NOT EXISTS trg_vl_ins_sub BEFORE INSERT ON voucher_lines BEGIN
  SELECT RAISE(ABORT,'معین تفصیلی نامتناسب با حساب یا غیرفعال است')
   WHERE NEW.sub_id IS NOT NULL
     AND NOT EXISTS (SELECT 1 FROM subledgers s WHERE s.id=NEW.sub_id AND s.account_id=NEW.account_id AND s.active=1);
END;

-- ============ خلاصه مانده به مرکز هزینه/کارکرد ============
CREATE TABLE IF NOT EXISTS bal_cc (
  year_id        INTEGER NOT NULL,
  account_id     INTEGER NOT NULL,
  cost_center_id INTEGER NOT NULL DEFAULT 0,
  function_id    INTEGER NOT NULL DEFAULT 0,
  debit          INTEGER NOT NULL DEFAULT 0,
  credit         INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (year_id, account_id, cost_center_id, function_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ix_bcc_cc ON bal_cc(cost_center_id, account_id) WHERE cost_center_id<>0;
CREATE INDEX IF NOT EXISTS ix_bcc_fn ON bal_cc(function_id, account_id) WHERE function_id<>0;
CREATE TRIGGER IF NOT EXISTS trg_v_post_sum_cc AFTER UPDATE OF status ON vouchers
WHEN NEW.status='posted' AND OLD.status='draft' BEGIN
  INSERT INTO bal_cc(year_id,account_id,cost_center_id,function_id,debit,credit)
  SELECT NEW.year_id,l.account_id,COALESCE(l.cost_center_id,0),COALESCE(l.function_id,0),SUM(l.debit),SUM(l.credit)
  FROM voucher_lines l WHERE l.voucher_id=NEW.id
  GROUP BY l.account_id,COALESCE(l.cost_center_id,0),COALESCE(l.function_id,0)
  ON CONFLICT(year_id,account_id,cost_center_id,function_id) DO UPDATE SET debit=debit+excluded.debit,credit=credit+excluded.credit;
END;
CREATE TRIGGER IF NOT EXISTS trg_v_unpost_sum_cc AFTER UPDATE OF status ON vouchers
WHEN NEW.status='draft' AND OLD.status='posted' BEGIN
  INSERT INTO bal_cc(year_id,account_id,cost_center_id,function_id,debit,credit)
  SELECT OLD.year_id,l.account_id,COALESCE(l.cost_center_id,0),COALESCE(l.function_id,0),-SUM(l.debit),-SUM(l.credit)
  FROM voucher_lines l WHERE l.voucher_id=OLD.id
  GROUP BY l.account_id,COALESCE(l.cost_center_id,0),COALESCE(l.function_id,0)
  ON CONFLICT(year_id,account_id,cost_center_id,function_id) DO UPDATE SET debit=debit+excluded.debit,credit=credit+excluded.credit;
END;

-- ============ هزینه جذب نشده ============
INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('8116','هزینه‌های جذب‌نشده سربار ساخت',3,'D','expense',NULL,0,1);
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='81' AND level=2) WHERE code='8116' AND parent_id IS NULL;
CREATE TABLE IF NOT EXISTS prod_absorption (
  id             INTEGER PRIMARY KEY,
  order_id       INTEGER NOT NULL REFERENCES prod_orders(id),
  year_id        INTEGER NOT NULL REFERENCES fiscal_years(id),
  actual         INTEGER NOT NULL DEFAULT 0,
  absorbed       INTEGER NOT NULL DEFAULT 0,
  unabsorbed     INTEGER NOT NULL DEFAULT 0,
  voucher_id     INTEGER REFERENCES vouchers(id),
  cost_center_id INTEGER REFERENCES cost_centers(id),
  note           TEXT,
  UNIQUE (order_id, year_id)
);
CREATE INDEX IF NOT EXISTS ix_pa_year ON prod_absorption(year_id);
ALTER TABLE prod_orders ADD COLUMN cost_center_id INTEGER REFERENCES cost_centers(id);
ALTER TABLE prod_costs  ADD COLUMN cost_center_id INTEGER REFERENCES cost_centers(id);
CREATE VIEW IF NOT EXISTS v_prod_cost AS
SELECT o.id,o.no,o.product_id,o.year_id,o.status,
 COALESCE(c.material,0) material,COALESCE(c.labor,0) labor,COALESCE(c.overhead,0) overhead,
 COALESCE(c.depreciation,0) depreciation,COALESCE(c.total,0) received,
 (COALESCE(c.material,0)+COALESCE(c.labor,0)+COALESCE(c.overhead,0)+COALESCE(c.depreciation,0)-COALESCE(c.total,0)) unabsorbed
FROM prod_orders o LEFT JOIN prod_order_cost c ON c.order_id=o.id;

-- ============ ملزومات تفصیلی ============
INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('1307','موجودی ملزومات و مواد مصرفی',3,'D','asset',NULL,0,1),
 ('8117','هزینه ملزومات و مواد مصرفی',3,'D','expense',NULL,0,1);
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='13' AND level=2) WHERE code='1307' AND parent_id IS NULL;
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='81' AND level=2) WHERE code='8117' AND parent_id IS NULL;
CREATE TABLE IF NOT EXISTS supplies (
  id                INTEGER PRIMARY KEY,
  code              TEXT NOT NULL UNIQUE,
  name              TEXT NOT NULL,
  unit              TEXT NOT NULL DEFAULT 'عدد',
  category          TEXT,
  warehouse_id      INTEGER REFERENCES warehouses(id),
  asset_account_id  INTEGER NOT NULL REFERENCES accounts(id),
  expense_account_id INTEGER REFERENCES accounts(id),
  min_stock         REAL NOT NULL DEFAULT 0,
  buy_price         INTEGER NOT NULL DEFAULT 0,
  cost_center_id    INTEGER REFERENCES cost_centers(id),
  active            INTEGER NOT NULL DEFAULT 1,
  note              TEXT
);
CREATE INDEX IF NOT EXISTS ix_sup_name ON supplies(name);
CREATE TABLE IF NOT EXISTS supply_moves (
  id             INTEGER PRIMARY KEY,
  supply_id      INTEGER NOT NULL REFERENCES supplies(id),
  doc_id         INTEGER NOT NULL REFERENCES documents(id),
  warehouse_id   INTEGER REFERENCES warehouses(id),
  cost_center_id INTEGER REFERENCES cost_centers(id),
  date           TEXT NOT NULL,
  qty            REAL NOT NULL CHECK (qty<>0),
  unit_price     INTEGER NOT NULL DEFAULT 0,
  amount         INTEGER NOT NULL DEFAULT 0,
  kind           TEXT NOT NULL CHECK (kind IN ('in','out','return')),
  voucher_id     INTEGER REFERENCES vouchers(id),
  note           TEXT
);
CREATE INDEX IF NOT EXISTS ix_smv_supply ON supply_moves(supply_id, date);
CREATE INDEX IF NOT EXISTS ix_smv_doc ON supply_moves(doc_id);

-- ============ کدینگ هزینه بیشتر (سپیدار → ۴ رقم) ============
INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('8118','هزینه سوخت و آب و برق و گاز کارخانه',3,'D','expense',NULL,0,1),
 ('8119','تعمیر و نگهداری ماشین‌آلات و تجهیزات تولید',3,'D','expense',NULL,0,1),
 ('8120','هزینه مواد مصرفی غیرمستقیم تولید',3,'D','expense',NULL,0,1),
 ('8121','هزینه حمل بار به کارخانه',3,'D','expense',NULL,0,1),
 ('8122','سایر هزینه‌های سربار ساخت',3,'D','expense',NULL,0,1),
 ('8123','هزینه سفر، اقامت و مأموریت',3,'D','expense',NULL,0,1),
 ('8124','هزینه پذیرایی و آبدارخانه',3,'D','expense',NULL,0,1),
 ('8125','هزینه آموزش کارکنان',3,'D','expense',NULL,0,1),
 ('8126','حق‌الزحمه، حق‌الوکاله و مشاوره',3,'D','expense',NULL,0,1),
 ('8127','تبلیغات، بازاریابی و پورسانت فروش',3,'D','expense',NULL,0,1),
 ('8128','هزینه بسته‌بندی و انبارداری فروش',3,'D','expense',NULL,0,1),
 ('8129','هزینه مطالبات سوخت‌شده و مشکوک‌الوصول',3,'D','expense',NULL,0,1),
 ('8130','سایر هزینه‌های عملیاتی',3,'D','expense',NULL,0,1);
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='81' AND level=2)
 WHERE code IN ('8118','8119','8120','8121','8122','8123','8124','8125','8126','8127','8128','8129','8130') AND parent_id IS NULL;

INSERT OR IGNORE INTO settings(key,value) VALUES ('cost_track_mode','nature'),('cost_cc_required','0'),('absorb_auto','0');
