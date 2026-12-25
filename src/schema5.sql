-- حساب‌یار — مهاجرت ۵: افزودن نوع سند «سفارش تولید» (prod_order) به جدول documents
-- جدول documents CHECK نوع سند دارد؛ در SQLite تغییر CHECK می‌طلبد ساختن دوباره‌ی جدول.
-- این فایل فقط یک بار (user_version ۴ ← ۵) اجرا می‌شود. ترتیب عملیات داخل تراکنش مهاجرت است:
-- حذف‌های وابسته (stock_moves/doc_lines → documents) و سپس کپی ردیف‌ها. هیچ ردیفی از دست نمی‌رود.

DROP TRIGGER IF EXISTS trg_d_ins;
DROP TRIGGER IF EXISTS trg_d_ins_no;
DROP TRIGGER IF EXISTS trg_d_upd;
DROP TRIGGER IF EXISTS trg_d_del;

DROP INDEX IF EXISTS ix_docs_kind_date;
DROP INDEX IF EXISTS ix_docs_party_date;
DROP INDEX IF EXISTS ix_docs_due;
DROP INDEX IF EXISTS ix_docs_voucher;

CREATE TEMP TABLE _d5 AS SELECT * FROM documents;

DROP TABLE documents;

CREATE TABLE documents (
  id           INTEGER PRIMARY KEY,
  kind         TEXT NOT NULL CHECK (kind IN ('sale','buy','sret','bret','rc','py','ex','ftr','wtr','adj','prod_order')),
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

INSERT INTO documents SELECT * FROM _d5;
DROP TABLE _d5;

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
