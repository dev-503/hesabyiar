-- حساب‌یار — مهاجرت ۳: جدول‌های حسابداری تولیدی (قوانین سپیدار)
-- این فایل فقط یک بار (زمانی که user_version از ۲ به ۳ ارتقا می‌یابد) اجرا می‌شود.
-- حساب‌های تولیدی در مهاجرت ۴ (schema4.sql) تعریف می‌شوند.
-- قواعد مشترک: مبالغ ریال (عدد صحیح)، تاریخ شمسی 'YYYY/MM/DD'.

-- ============================ صورت مواد (BOM) ============================
CREATE TABLE boms (
  id INTEGER PRIMARY KEY,
  product_id INTEGER NOT NULL REFERENCES products(id),
  version TEXT NOT NULL DEFAULT '1',
  name TEXT,
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','inactive')),
  note TEXT,
  created_by TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (product_id, version)
);
CREATE INDEX ix_bom_product ON boms(product_id, status);

CREATE TABLE bom_lines (
  id INTEGER PRIMARY KEY,
  bom_id INTEGER NOT NULL REFERENCES boms(id) ON DELETE RESTRICT,
  component_id INTEGER NOT NULL REFERENCES products(id),
  qty REAL NOT NULL CHECK (qty > 0),
  note TEXT,
  UNIQUE (bom_id, component_id)
);
CREATE INDEX ix_boml_bom ON bom_lines(bom_id);

-- ============================ سفارشات تولید ============================
CREATE TABLE prod_orders (
  id INTEGER PRIMARY KEY,
  no INTEGER,
  product_id INTEGER NOT NULL REFERENCES products(id),
  qty INTEGER NOT NULL CHECK (qty > 0),
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','in_progress','closed','cancelled')),
  year_id INTEGER NOT NULL REFERENCES fiscal_years(id),
  date TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  bom_id INTEGER REFERENCES boms(id),
  note TEXT,
  created_by TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (year_id, no)
);
CREATE INDEX ix_po_product ON prod_orders(product_id, status);
CREATE INDEX ix_po_year ON prod_orders(year_id, status);

-- مصرف مواد در تولید (هر سند مصرف/برگشت، یک یا چند کالا را در بر می‌گیرد)
CREATE TABLE prod_issues (
  id INTEGER PRIMARY KEY,
  order_id INTEGER NOT NULL REFERENCES prod_orders(id) ON DELETE RESTRICT,
  doc_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  component_id INTEGER NOT NULL REFERENCES products(id),
  warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
  qty REAL NOT NULL CHECK (qty <> 0),     -- مثبت = مصرف، منفی = برگشت مصرف
  amount INTEGER NOT NULL DEFAULT 0,     -- بهای میانگین موزون محاسبه‌شده
  kind TEXT NOT NULL DEFAULT 'issue' CHECK (kind IN ('issue','return')),
  note TEXT,
  UNIQUE (doc_id, component_id)
);
CREATE INDEX ix_pi_order ON prod_issues(order_id);
CREATE INDEX ix_pi_doc ON prod_issues(doc_id);

-- هزینه‌های تولید (نیروی کار، سربار، استهلاک)
CREATE TABLE prod_costs (
  id INTEGER PRIMARY KEY,
  order_id INTEGER NOT NULL REFERENCES prod_orders(id) ON DELETE RESTRICT,
  doc_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  account_id INTEGER NOT NULL REFERENCES accounts(id),
  amount INTEGER NOT NULL CHECK (amount > 0),
  date TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  kind TEXT NOT NULL DEFAULT 'labor' CHECK (kind IN ('labor','overhead','depreciation')),
  note TEXT,
  UNIQUE (doc_id, account_id)
);
CREATE INDEX ix_pc_order ON prod_costs(order_id);

-- دریافت کالای تولیدی (اتمام تولید)
CREATE TABLE prod_receipts (
  id INTEGER PRIMARY KEY,
  order_id INTEGER NOT NULL REFERENCES prod_orders(id) ON DELETE RESTRICT,
  doc_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
  qty INTEGER NOT NULL CHECK (qty > 0),
  amount INTEGER NOT NULL DEFAULT 0,     -- کل هزینه‌ی تولید (از WIP)
  warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
  note TEXT,
  UNIQUE (doc_id, order_id)
);
CREATE INDEX ix_pr_order ON prod_receipts(order_id);

-- جدول خلاصه‌ی هزینه‌ی هر سفارش (برای گزارش و محاسبه‌ی بهای میانگین)
CREATE TABLE prod_order_cost (
  order_id INTEGER PRIMARY KEY REFERENCES prod_orders(id) ON DELETE RESTRICT,
  material INTEGER NOT NULL DEFAULT 0,
  labor INTEGER NOT NULL DEFAULT 0,
  overhead INTEGER NOT NULL DEFAULT 0,
  depreciation INTEGER NOT NULL DEFAULT 0,
  total INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL DEFAULT (datetime('now','localtime'))
) WITHOUT ROWID;
