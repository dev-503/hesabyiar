-- حساب‌یار — مهاجرت ۴: کدینگ حسابداری تولیدی (سپیدار) + جداول تولید و بهای تمام‌شده
-- یک بار (user_version ۳ ← ۴) اجرا می‌شود و اجرای دوباره‌اش بی‌خطر است (IF NOT EXISTS / OR IGNORE).
-- مبالغ ریال؛ تاریخ شمسی 'YYYY/MM/DD'؛ بهای موجودی: میانگین موزون متحرک.
-- هیچ ردیف قبلی بازنویسی یا حذف نمی‌شود.

-- ============================ پارامتر ============================
INSERT OR IGNORE INTO settings(key,value) VALUES ('biz_type','trade');

-- ============================ حساب‌های جدید ============================
-- ماهیت: D = بدهکار، C = بستانکار؛ نوع: asset liability equity revenue cost expense temp
INSERT OR IGNORE INTO accounts(code,name,level,nature,kind,detail_type,stmt,is_system) VALUES
 ('1303','سرمایه در جریان تولید (کالای در جریان ساخت)',3,'D','asset',NULL,0,1),
 ('1304','موجودی محصولات تولیدی',3,'D','asset',NULL,0,1),
 ('1305','موجودی بسته‌بندی',3,'D','asset',NULL,0,0),
 ('1306','موجودی مواد اولیه',3,'D','asset',NULL,0,0),
 ('8112','هزینه مواد مستقیم مصرفی',3,'D','expense',NULL,0,1),
 ('8113','هزینه حقوق و دستمزد مستقیم',3,'D','expense',NULL,0,1),
 ('8114','هزینه‌های سربار ساخت (جذب‌شده)',3,'D','expense',NULL,0,1),
 ('8115','هزینه استهلاک تولید',3,'D','expense',NULL,0,1);

-- ============================ بستن درخت حساب‌ها ============================
-- حساب‌های جدید معین، زیر «کل» ۱۳ (موجودی کالا) و «کل» ۸۱ (هزینه‌ها) ثبت می‌شوند
UPDATE accounts SET parent_id = (SELECT p.id FROM accounts p WHERE p.code = '13' AND p.level = 2)
 WHERE code IN ('1303','1304','1305','1306') AND parent_id IS NULL;
UPDATE accounts SET parent_id = (SELECT p.id FROM accounts p WHERE p.code = '81' AND p.level = 2)
 WHERE code IN ('8112','8113','8114','8115') AND parent_id IS NULL;

-- ============================ تریگرهای خلاصه‌ی هزینه‌ی سفارش ============================
-- prod_order_cost یک rollup زنده است: مواد/نیروی‌کار/سربار/استهلاک جمع می‌شوند و
-- total = بهای کل دریافت‌شده (کارکرد‌ها). کاردرجریان = جمع هزینه‌ها − total
CREATE TRIGGER IF NOT EXISTS trg_poc_issue AFTER INSERT ON prod_issues BEGIN
  INSERT INTO prod_order_cost(order_id, material) VALUES (NEW.order_id, NEW.amount)
  ON CONFLICT(order_id) DO UPDATE SET material = material + NEW.amount, updated_at = datetime('now','localtime');
END;
CREATE TRIGGER IF NOT EXISTS trg_poc_issue_del AFTER DELETE ON prod_issues BEGIN
  UPDATE prod_order_cost SET material = material - OLD.amount, updated_at = datetime('now','localtime') WHERE order_id = OLD.order_id;
END;
CREATE TRIGGER IF NOT EXISTS trg_poc_cost AFTER INSERT ON prod_costs BEGIN
  INSERT INTO prod_order_cost(order_id, material, labor, overhead, depreciation)
  VALUES (NEW.order_id, 0,
    CASE WHEN NEW.kind='labor' THEN NEW.amount ELSE 0 END,
    CASE WHEN NEW.kind='overhead' THEN NEW.amount ELSE 0 END,
    CASE WHEN NEW.kind='depreciation' THEN NEW.amount ELSE 0 END)
  ON CONFLICT(order_id) DO UPDATE SET
    labor = labor + (CASE WHEN NEW.kind='labor' THEN NEW.amount ELSE 0 END),
    overhead = overhead + (CASE WHEN NEW.kind='overhead' THEN NEW.amount ELSE 0 END),
    depreciation = depreciation + (CASE WHEN NEW.kind='depreciation' THEN NEW.amount ELSE 0 END),
    updated_at = datetime('now','localtime');
END;
CREATE TRIGGER IF NOT EXISTS trg_poc_cost_del AFTER DELETE ON prod_costs BEGIN
  UPDATE prod_order_cost SET
    labor = labor - (CASE WHEN OLD.kind='labor' THEN OLD.amount ELSE 0 END),
    overhead = overhead - (CASE WHEN OLD.kind='overhead' THEN OLD.amount ELSE 0 END),
    depreciation = depreciation - (CASE WHEN OLD.kind='depreciation' THEN OLD.amount ELSE 0 END),
    updated_at = datetime('now','localtime') WHERE order_id = OLD.order_id;
END;
CREATE TRIGGER IF NOT EXISTS trg_poc_receipt AFTER INSERT ON prod_receipts BEGIN
  UPDATE prod_order_cost SET total = total + NEW.amount, updated_at = datetime('now','localtime') WHERE order_id = NEW.order_id;
END;
CREATE TRIGGER IF NOT EXISTS trg_poc_receipt_del AFTER DELETE ON prod_receipts BEGIN
  UPDATE prod_order_cost SET total = total - OLD.amount, updated_at = datetime('now','localtime') WHERE order_id = OLD.order_id;
END;
