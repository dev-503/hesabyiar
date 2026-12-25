-- حساب‌یار بازرگانی — مهاجرت ۲: حقوق و دستمزد، شرکا و سهام
-- این فایل فقط یک بار (زمانی که user_version از ۱ به ۲ ارتقا می‌یابد) اجرا می‌شود.
-- قواعد مشترک: مبالغ ریال (عدد صحیح)، تاریخ شمسی 'YYYY/MM/DD'.

-- ============================ حساب‌های جدید کدینگ ============================
INSERT INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('3109','بیمه و تأمین اجتماعی پرداختنی',3,'C','liability',NULL,0,0),
 ('3110','سایر کسورات حقوق پرداختنی',3,'C','liability',NULL,0,0),
 ('3111','سود سهام پرداختنی',3,'C','liability','party',0,0),
 ('8111','بیمه سهم کارفرما',3,'D','expense',NULL,0,0);
UPDATE accounts SET parent_id=(SELECT p.id FROM accounts p WHERE p.code=substr(accounts.code,1,2))
 WHERE level=3 AND parent_id IS NULL;

-- پارامترهای پیش‌فرض حقوق (در تنظیمات قابل تغییرند)
INSERT OR IGNORE INTO settings(key,value) VALUES
 ('pay_ins_emp','7'),        -- بیمه سهم کارمند (٪)
 ('pay_ins_er','23'),        -- بیمه سهم کارفرما (٪)
 ('pay_ins_cap','0'),        -- سقف مبنای بیمه؛ ۰ = بدون سقف
 ('pay_tax_rate','0'),       -- نرخ مالیات حقوق (٪)؛ ۰ = محاسبه نشود
 ('pay_tax_threshold','0'),  -- معافیت مالیاتی ماهانه
 ('pay_days','30');          -- روز کارکرد ماه کامل

-- ============================ کارمندان و لیست حقوق ============================
CREATE TABLE employees (
  id INTEGER PRIMARY KEY,
  code TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  national_id TEXT, position TEXT, hire_date TEXT, insurance_no TEXT, mobile TEXT,
  base_salary INTEGER NOT NULL DEFAULT 0,    -- حقوق پایه‌ی ماهانه
  housing INTEGER NOT NULL DEFAULT 0,        -- حق مسکن
  food INTEGER NOT NULL DEFAULT 0,           -- بن/خواربار
  child INTEGER NOT NULL DEFAULT 0,          -- حق اولاد
  insured INTEGER NOT NULL DEFAULT 1,
  note TEXT,
  active INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX ix_emp_name ON employees(name);

CREATE TABLE payroll_runs (
  id INTEGER PRIMARY KEY,
  year_id INTEGER NOT NULL REFERENCES fiscal_years(id),
  month INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
  date TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  voucher_id INTEGER REFERENCES vouchers(id),
  paid_date TEXT,
  pay_voucher_id INTEGER REFERENCES vouchers(id),
  note TEXT,
  created_by TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (year_id, month)
);

CREATE TABLE payroll_slips (
  id INTEGER PRIMARY KEY,
  run_id INTEGER NOT NULL REFERENCES payroll_runs(id) ON DELETE RESTRICT,
  employee_id INTEGER NOT NULL REFERENCES employees(id),
  days INTEGER NOT NULL DEFAULT 30,
  base INTEGER NOT NULL DEFAULT 0,           -- حقوق پایه‌ی متناسب با روز کارکرد
  allowances INTEGER NOT NULL DEFAULT 0,     -- مجموع مزایای ثابت (متناسب)
  overtime INTEGER NOT NULL DEFAULT 0,
  bonus INTEGER NOT NULL DEFAULT 0,
  gross INTEGER NOT NULL DEFAULT 0,
  ins_emp INTEGER NOT NULL DEFAULT 0,        -- بیمه سهم کارمند
  ins_er INTEGER NOT NULL DEFAULT 0,         -- بیمه سهم کارفرما
  tax INTEGER NOT NULL DEFAULT 0,
  other_ded INTEGER NOT NULL DEFAULT 0,
  net INTEGER NOT NULL DEFAULT 0,
  paid_date TEXT,
  pay_voucher_id INTEGER REFERENCES vouchers(id),
  UNIQUE (run_id, employee_id)
);
CREATE INDEX ix_ps_emp ON payroll_slips(employee_id);
CREATE INDEX ix_ps_paid ON payroll_slips(run_id, paid_date);
CREATE INDEX ix_ps_payv ON payroll_slips(pay_voucher_id) WHERE pay_voucher_id IS NOT NULL;

-- ============================ شرکا و سهام ============================
-- سهامداران؛ هر سهامدار یک طرف‌حساب (تفصیلی حساب جاری شرکا) دارد
CREATE TABLE shareholders (
  id INTEGER PRIMARY KEY,
  party_id INTEGER NOT NULL UNIQUE REFERENCES parties(id),
  name TEXT NOT NULL, national_id TEXT, phone TEXT, note TEXT,
  active INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX ix_sh_name ON shareholders(name);

-- دفتر سهام: تعداد سهم علامت‌دار (افزایش +، کاهش −)
CREATE TABLE share_txns (
  id INTEGER PRIMARY KEY,
  date TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  shareholder_id INTEGER NOT NULL REFERENCES shareholders(id),
  kind TEXT NOT NULL CHECK (kind IN ('initial','issue','transfer_in','transfer_out')),
  shares INTEGER NOT NULL CHECK (shares <> 0),
  amount INTEGER NOT NULL DEFAULT 0,
  voucher_id INTEGER REFERENCES vouchers(id),
  link_id INTEGER,                          -- شناسه‌ی ردیف مقابل در انتقال
  note TEXT
);
CREATE INDEX ix_st_holder ON share_txns(shareholder_id, date);
CREATE INDEX ix_st_kind ON share_txns(kind, date);

-- تقسیم سود: هر بار توزیع، یک سند بدهکار «سود انباشته» و بستانکار «سود سهام پرداختنی» دارد
CREATE TABLE dividend_runs (
  id INTEGER PRIMARY KEY,
  year_id INTEGER NOT NULL REFERENCES fiscal_years(id),
  date TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]/[0-1][0-9]/[0-3][0-9]'),
  amount INTEGER NOT NULL CHECK (amount > 0),
  account_id INTEGER NOT NULL REFERENCES accounts(id),   -- منبع: سود انباشته یا موجودی نقد
  voucher_id INTEGER REFERENCES vouchers(id),
  pay_voucher_id INTEGER REFERENCES vouchers(id),
  paid_date TEXT,
  note TEXT,
  created_by TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now','localtime'))
);
CREATE TABLE dividend_slips (
  id INTEGER PRIMARY KEY,
  run_id INTEGER NOT NULL REFERENCES dividend_runs(id) ON DELETE RESTRICT,
  shareholder_id INTEGER NOT NULL REFERENCES shareholders(id),
  shares INTEGER NOT NULL DEFAULT 0,
  amount INTEGER NOT NULL DEFAULT 0,
  UNIQUE (run_id, shareholder_id)
);
