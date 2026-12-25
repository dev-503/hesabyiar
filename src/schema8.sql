-- مهاجرت ۸: سامانه مودیان، انبار امانی، مغایرت بانکی، manager عملیات، گزارش روزانه
-- idempotent: IF NOT EXISTS / OR IGNORE

-- ============ سامانه مودیان ============
CREATE TABLE IF NOT EXISTS tax_invoices (
  id            INTEGER PRIMARY KEY,
  doc_id        INTEGER REFERENCES documents(id),
  year_id       INTEGER REFERENCES fiscal_years(id),
  serial        TEXT,                    -- شماره منحصر به فرد فاکتور
  uid           TEXT,                    -- شناسه یکتای فاکتور (از مودیان)
  tax_id        TEXT,                    -- شناسه مالیاتی خریدار
  buyer_name    TEXT,
  amount        INTEGER NOT NULL DEFAULT 0,
  vat           INTEGER NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','sent','accepted','rejected','cancelled')),
  send_date     TEXT,
  response      TEXT,
  error         TEXT,
  created_at    TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  note          TEXT
);
CREATE INDEX IF NOT EXISTS ix_ti_status ON tax_invoices(status, send_date);
CREATE INDEX IF NOT EXISTS ix_ti_year ON tax_invoices(year_id);
INSERT OR IGNORE INTO settings(key,value) VALUES
 ('tax_api_url','https://malitor.ir/api'), ('tax_api_key',''), ('tax_company_id',''), ('tax_company_nid',''),
 ('tax_auto_send','0'), ('tax_prefix','TAX-');

-- ============ انبار امانی ============
CREATE TABLE IF NOT EXISTS consignments (
  id          INTEGER PRIMARY KEY,
  no          TEXT,
  party_id    INTEGER NOT NULL REFERENCES parties(id),
  kind        TEXT NOT NULL CHECK (kind IN ('in','out')),   -- in=کالای ما نزد طرف / out=کالای طرف نزد ما
  warehouse_id INTEGER REFERENCES warehouses(id),
  product_id  INTEGER NOT NULL REFERENCES products(id),
  qty         REAL NOT NULL,
  unit_price  INTEGER NOT NULL DEFAULT 0,
  amount      INTEGER NOT NULL DEFAULT 0,
  date        TEXT NOT NULL,
  status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','settled','returned')),
  due_date    TEXT,
  doc_id      INTEGER REFERENCES documents(id),
  note        TEXT,
  created_by  TEXT,
  created_at  TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_cons_party ON consignments(party_id, date);
CREATE INDEX IF NOT EXISTS ix_cons_status ON consignments(status);
CREATE INDEX IF NOT EXISTS ix_cons_prod ON consignments(product_id);
CREATE VIEW IF NOT EXISTS v_cons_balance AS
SELECT party_id, product_id, kind, SUM(qty) qty, SUM(amount) amount
FROM consignments WHERE status<>'returned' GROUP BY party_id,product_id,kind;

-- ============ صورت مغایرت بانکی ============
CREATE TABLE IF NOT EXISTS bank_recons (
  id          INTEGER PRIMARY KEY,
  year_id     INTEGER REFERENCES fiscal_years(id),
  treasury_id INTEGER NOT NULL REFERENCES treasuries(id),
  month       INTEGER NOT NULL,
  bank_balance INTEGER NOT NULL DEFAULT 0,     -- مانده بانک طبق صورتحساب بانک
  book_balance INTEGER NOT NULL DEFAULT 0,     -- مانده دفتر
  note        TEXT,
  status      TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','final')),
  created_at  TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE(year_id, treasury_id, month)
);
CREATE TABLE IF NOT EXISTS bank_recon_items (
  id          INTEGER PRIMARY KEY,
  recon_id    INTEGER NOT NULL REFERENCES bank_recons(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL CHECK (kind IN ('deposit','withdrawal','cheque','fee')),
  date        TEXT NOT NULL,
  description TEXT,
  amount      INTEGER NOT NULL,
  cleared     INTEGER NOT NULL DEFAULT 0,
  ref         TEXT
);
CREATE INDEX IF NOT EXISTS ix_bri_recon ON bank_recon_items(recon_id);

-- ============ حواله انبار / حواله مصرف ============
CREATE TABLE IF NOT EXISTS transfers (
  id            INTEGER PRIMARY KEY,
  no            INTEGER,
  year_id       INTEGER REFERENCES fiscal_years(id),
  date          TEXT NOT NULL,
  kind          TEXT NOT NULL CHECK (kind IN ('warehouse','consumption')),
  from_wh       INTEGER REFERENCES warehouses(id),
  to_wh         INTEGER REFERENCES warehouses(id),
  to_cost_center INTEGER REFERENCES cost_centers(id),
  to_order      INTEGER REFERENCES prod_orders(id),
  status        TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','posted')),
  doc_id        INTEGER REFERENCES documents(id),
  voucher_id    INTEGER REFERENCES vouchers(id),
  note          TEXT,
  created_by    TEXT,
  created_at    TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE TABLE IF NOT EXISTS transfer_lines (
  id          INTEGER PRIMARY KEY,
  transfer_id INTEGER NOT NULL REFERENCES transfers(id) ON DELETE CASCADE,
  product_id  INTEGER NOT NULL REFERENCES products(id),
  qty         REAL NOT NULL,
  unit_price  INTEGER NOT NULL DEFAULT 0,
  amount      INTEGER NOT NULL DEFAULT 0,
  note        TEXT
);
CREATE INDEX IF NOT EXISTS ix_tl_transfer ON transfer_lines(transfer_id);
CREATE INDEX IF NOT EXISTS ix_trans_date ON transfers(date, status);

-- ============ مدیریت عملیات (ورود/خروج عملیات) ============
CREATE TABLE IF NOT EXISTS operations (
  id          INTEGER PRIMARY KEY,
  no          INTEGER,
  year_id     INTEGER REFERENCES fiscal_years(id),
  date        TEXT NOT NULL,
  kind        TEXT NOT NULL CHECK (kind IN ('in','out','transfer')),
  category    TEXT,
  reference   TEXT,
  party_id    INTEGER REFERENCES parties(id),
  amount      INTEGER NOT NULL DEFAULT 0,
  status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','done','cancelled')),
  doc_id      INTEGER REFERENCES documents(id),
  voucher_id  INTEGER REFERENCES vouchers(id),
  note        TEXT,
  created_by  TEXT,
  created_at  TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_ops_date ON operations(date, kind);
CREATE INDEX IF NOT EXISTS ix_ops_status ON operations(status);
CREATE TABLE IF NOT EXISTS operation_items (
  id          INTEGER PRIMARY KEY,
  operation_id INTEGER NOT NULL REFERENCES operations(id) ON DELETE CASCADE,
  product_id  INTEGER REFERENCES products(id),
  qty         REAL NOT NULL DEFAULT 0,
  unit_price  INTEGER NOT NULL DEFAULT 0,
  amount      INTEGER NOT NULL DEFAULT 0,
  note        TEXT
);
CREATE INDEX IF NOT EXISTS ix_oi_op ON operation_items(operation_id);

-- حساب عملیات متفرقه
INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('6204','درآمد عملیات متفرقه',3,'C','revenue',NULL,0,0),
 ('8131','هزینه عملیات متفرقه',3,'D','expense',NULL,0,0);
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='62' AND level=2) WHERE code='6204' AND parent_id IS NULL;
UPDATE accounts SET parent_id=(SELECT id FROM accounts WHERE code='81' AND level=2) WHERE code='8131' AND parent_id IS NULL;
