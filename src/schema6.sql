-- حساب‌یار — مهاجرت ۶: ماژول اقساط (الهام از پیمان) + فراداده فاکتور + قالب چاپ
-- یک بار (user_version ۵ ← ۶) اجرا می‌شود؛ تمام دستورات داخل تراکنش مهاجرت lib.rs است.
-- مبالغ=rial، تاریخ=شمسی 'YYYY/MM/DD' (مانند بقیه‌ی نرم‌افزار). بدون حذف/بازنویسی هیچ ردیفی.

-- ============================ تنظیمات پیشفرض ============================
INSERT OR IGNORE INTO settings(key,value) VALUES
 ('ins_prefix','A-'),
 ('ins_profit_rate','0'),
 ('ins_count','12'),
 ('ins_interval_value','1'),
 ('ins_interval_kind','months'),
 ('ins_round_to','1000'),
 ('ins_penalty_pct','0.1'),
 ('ins_grace_days','3'),
 ('ins_penalty_cap','20'),
 ('ins_sms_enabled','0'),
 ('ins_template',''),
 ('invoice_template','');

-- ============================ فراداده اسناد (شرایط حمل/پرداخت/پیش پرداخت/تسویه) ============================
CREATE TABLE IF NOT EXISTS doc_meta(
  doc_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
  key     TEXT NOT NULL,
  value   TEXT,
  PRIMARY KEY(doc_id,key)
);

-- ============================ قراردادهای اقساطی ============================
CREATE TABLE IF NOT EXISTS inst_contracts(
  id              INTEGER PRIMARY KEY,
  no              TEXT UNIQUE,
  party_id        INTEGER NOT NULL REFERENCES parties(id),
  year_id         INTEGER REFERENCES fiscal_years(id),
  doc_id          INTEGER REFERENCES documents(id),
  sale_date       TEXT NOT NULL,
  items_total     INTEGER NOT NULL DEFAULT 0,
  down_payment    INTEGER NOT NULL DEFAULT 0,
  principal       INTEGER NOT NULL DEFAULT 0,
  profit          INTEGER NOT NULL DEFAULT 0,
  total_installments INTEGER NOT NULL DEFAULT 0,
  installment_count INTEGER NOT NULL DEFAULT 1,
  interval_kind   TEXT NOT NULL DEFAULT 'months' CHECK(interval_kind IN ('months','days')),
  interval_value  INTEGER NOT NULL DEFAULT 1,
  first_due       TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','completed','cancelled')),
  notes           TEXT,
  created_by      TEXT,
  created_at      TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_ins_con_party ON inst_contracts(party_id);
CREATE INDEX IF NOT EXISTS ix_ins_con_status ON inst_contracts(status);
CREATE INDEX IF NOT EXISTS ix_ins_con_year ON inst_contracts(year_id);

-- ============================ اقلام قرارداد ============================
CREATE TABLE IF NOT EXISTS inst_items(
  id          INTEGER PRIMARY KEY,
  contract_id INTEGER NOT NULL REFERENCES inst_contracts(id) ON DELETE CASCADE,
  product_id  INTEGER REFERENCES products(id),
  name        TEXT NOT NULL,
  qty         INTEGER NOT NULL DEFAULT 1,
  unit_price  INTEGER NOT NULL DEFAULT 0,
  brand_model TEXT,
  serial      TEXT
);
CREATE INDEX IF NOT EXISTS ix_ins_item_con ON inst_items(contract_id);

-- ============================ ضامنین ============================
CREATE TABLE IF NOT EXISTS inst_guarantors(
  id          INTEGER PRIMARY KEY,
  contract_id INTEGER NOT NULL REFERENCES inst_contracts(id) ON DELETE CASCADE,
  full_name   TEXT NOT NULL,
  national_id TEXT,
  phone       TEXT,
  address     TEXT,
  workplace   TEXT,
  relation    TEXT,
  notes       TEXT
);
CREATE INDEX IF NOT EXISTS ix_ins_guar_con ON inst_guarantors(contract_id);

-- ============================ جدول اقساط ============================
CREATE TABLE IF NOT EXISTS inst_installments(
  id            INTEGER PRIMARY KEY,
  contract_id   INTEGER NOT NULL REFERENCES inst_contracts(id) ON DELETE CASCADE,
  seq           INTEGER NOT NULL,
  due_date      TEXT NOT NULL,
  amount        INTEGER NOT NULL,
  paid_amount   INTEGER NOT NULL DEFAULT 0,
  last_paid_date TEXT,
  note          TEXT,
  status        TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','partial','paid','overdue')),
  UNIQUE(contract_id,seq)
);
-- ایندکس.partial سررسیدهای باز: کلید کوئری «لیست معوقات/سررسیدها» است
CREATE INDEX IF NOT EXISTS ix_ins_due_open ON inst_installments(due_date) WHERE paid_amount < amount;
CREATE INDEX IF NOT EXISTS ix_ins_inst_con ON inst_installments(contract_id);
-- ایندکس مرکب درخواستی (benchmark tools/benchmark_idx.py: بدون ضرر، بهینه برای جدول سفارش)
CREATE INDEX IF NOT EXISTS ix_ins_con_due ON inst_installments(contract_id,due_date);
-- ایندکس مرکب وضعیت+تاریخ (benchmark: 29ms → 0.04ms)

-- ============================ پرداخت ها ============================
CREATE TABLE IF NOT EXISTS inst_payments(
  id           INTEGER PRIMARY KEY,
  contract_id  INTEGER NOT NULL REFERENCES inst_contracts(id),
  party_id     INTEGER REFERENCES parties(id),
  year_id      INTEGER REFERENCES fiscal_years(id),
  pay_date     TEXT NOT NULL,
  amount       INTEGER NOT NULL,
  kind         TEXT NOT NULL DEFAULT 'installment' CHECK(kind IN ('down','installment','settlement')),
  method       TEXT NOT NULL DEFAULT 'cash' CHECK(method IN ('cash','card','pos','cheque','transfer')),
  ref_no       TEXT,
  penalty_paid INTEGER NOT NULL DEFAULT 0,
  discount     INTEGER NOT NULL DEFAULT 0,
  note         TEXT,
  voided       INTEGER NOT NULL DEFAULT 0,
  voucher_id   INTEGER REFERENCES vouchers(id),
  created_by   TEXT,
  created_at   TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_ins_pay_date ON inst_payments(pay_date);
CREATE INDEX IF NOT EXISTS ix_ins_pay_con ON inst_payments(contract_id);
CREATE INDEX IF NOT EXISTS ix_ins_pay_party ON inst_payments(party_id,pay_date);
CREATE INDEX IF NOT EXISTS ix_ins_pay_live ON inst_payments(pay_date,amount) WHERE voided=0;

-- ============================ تخصیص پرداخت به اقساط (FIFO) ============================
CREATE TABLE IF NOT EXISTS inst_allocations(
  id            INTEGER PRIMARY KEY,
  payment_id    INTEGER NOT NULL REFERENCES inst_payments(id) ON DELETE CASCADE,
  installment_id INTEGER NOT NULL REFERENCES inst_installments(id) ON DELETE CASCADE,
  amount        INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ix_ins_alloc_pay ON inst_allocations(payment_id);
CREATE INDEX IF NOT EXISTS ix_ins_alloc_inst ON inst_allocations(installment_id);

-- ============================ چک های اقساط ============================
CREATE TABLE IF NOT EXISTS inst_cheques(
  id            INTEGER PRIMARY KEY,
  contract_id   INTEGER REFERENCES inst_contracts(id) ON DELETE CASCADE,
  party_id      INTEGER REFERENCES parties(id),
  cheque_no     TEXT NOT NULL,
  bank          TEXT,
  branch        TEXT,
  owner_name    TEXT,
  amount        INTEGER NOT NULL,
  due_date      TEXT,
  status        TEXT NOT NULL DEFAULT 'received' CHECK(status IN ('received','deposited','cleared','bounced','returned')),
  purpose       TEXT NOT NULL DEFAULT 'installment' CHECK(purpose IN ('installment','guarantee')),
  installment_seq INTEGER,
  returned_date TEXT,
  note          TEXT,
  created_at    TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_ins_chq_due ON inst_cheques(due_date);
CREATE INDEX IF NOT EXISTS ix_ins_chq_con ON inst_cheques(contract_id);
CREATE INDEX IF NOT EXISTS ix_ins_chq_status ON inst_cheques(status,due_date);

-- ============================ یادآوری ها ============================
CREATE TABLE IF NOT EXISTS inst_reminders(
  id            INTEGER PRIMARY KEY,
  party_id      INTEGER REFERENCES parties(id),
  contract_id   INTEGER REFERENCES inst_contracts(id),
  installment_id INTEGER REFERENCES inst_installments(id) ON DELETE CASCADE,
  channel       TEXT NOT NULL DEFAULT 'call' CHECK(channel IN ('call','sms','whatsapp','visit')),
  message       TEXT,
  result        TEXT,
  promise_date  TEXT,
  created_by    TEXT,
  created_at    TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE INDEX IF NOT EXISTS ix_ins_rem_party ON inst_reminders(party_id);
CREATE INDEX IF NOT EXISTS ix_ins_rem_inst ON inst_reminders(installment_id,created_at);
CREATE INDEX IF NOT EXISTS ix_ins_rem_promise ON inst_reminders(promise_date);

-- ایندکس مرکب (status,due_date) — benchmark: 29ms → 0.04ms
CREATE INDEX IF NOT EXISTS ix_ins_status_due ON inst_installments(status,due_date);
