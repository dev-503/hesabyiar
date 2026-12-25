// هسته محاسبات و اعتبارسنجی حسابداری — سمت Rust
// تمام محاسبات ریالی (صحیح، بدون خطای ممیز شناور) و کنترل‌های حیاتی
// قبل از ثبت در SQLite از این ماژول عبور می‌کنند.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as J};

/// یک ردیف فاکتور ورودی
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct InvLineIn {
    pub product_id: i64,
    pub qty: f64,
    pub unit_price: i64,
    #[serde(default)]
    pub discount: i64,
    #[serde(default)]
    pub tax_exempt: bool,
    #[serde(default)]
    pub description: Option<String>,
}

/// یک ردیف فاکتور محاسبه‌شده (تمام مبالغ به ریال صحیح)
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct InvLineCalc {
    pub product_id: i64,
    pub qty_bits_ok: bool,
    pub gross: i64,
    pub discount: i64,
    pub net_before_hdr_disc: i64,
    pub alloc_disc: i64,
    pub alloc_extra: i64,
    pub vat: i64,
    pub amount: i64,
}

/// خروجی محاسبه کامل فاکتور
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct InvTotals {
    pub gross: i64,
    pub line_disc: i64,
    pub subtotal: i64,
    pub header_disc: i64,
    pub extra: i64,
    pub vat: i64,
    pub total: i64,
    pub lines: Vec<InvLineCalc>,
}

/// یک ردیف سند حسابداری برای اعتبارسنجی
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VoucherLineIn {
    pub account_id: i64,
    #[serde(default)]
    pub debit: i64,
    #[serde(default)]
    pub credit: i64,
    #[serde(default)]
    pub party_id: Option<i64>,
    #[serde(default)]
    pub bank_id: Option<i64>,
    #[serde(default)]
    pub sub_id: Option<i64>,
}

/// محاسبه دقیق فاکتور در سمت Rust (ریال صحیح، تقسیم متناسب تخفیف و هزینه حمل روی ردیف‌ها)
pub fn calc_invoice(
    lines: &[InvLineIn],
    header_disc: i64,
    extra: i64,
    vat_rate: f64,
) -> Result<InvTotals, String> {
    if lines.is_empty() {
        return Err("حداقل یک ردیف کالا برای فاکتور لازم است".into());
    }
    if header_disc < 0 {
        return Err("تخفیف کل نمی‌تواند منفی باشد".into());
    }
    if extra < 0 {
        return Err("هزینه حمل/اضافی نمی‌تواند منفی باشد".into());
    }
    if !(0.0..=100.0).contains(&vat_rate) || !vat_rate.is_finite() {
        return Err("نرخ ارزش افزوده نامعتبر است".into());
    }

    let mut gross_sum: i64 = 0;
    let mut line_disc_sum: i64 = 0;
    let mut base_amounts: Vec<i64> = Vec::with_capacity(lines.len());
    let mut grosses: Vec<i64> = Vec::with_capacity(lines.len());

    for (idx, l) in lines.iter().enumerate() {
        if l.product_id <= 0 {
            return Err(format!("کالای ردیف {} نامعتبر است", idx + 1));
        }
        if !l.qty.is_finite() || l.qty <= 0.0 {
            return Err(format!("تعداد ردیف {} باید بیشتر از صفر باشد", idx + 1));
        }
        if l.unit_price < 0 {
            return Err(format!("مبلغ واحد ردیف {} نمی‌تواند منفی باشد", idx + 1));
        }
        if l.discount < 0 {
            return Err(format!("تخفیف ردیف {} نمی‌تواند منفی باشد", idx + 1));
        }
        let g = (l.qty * (l.unit_price as f64)).round() as i64;
        if l.discount > g {
            return Err(format!(
                "تخفیف ردیف {} از مبلغ کل ردیف بیشتر است",
                idx + 1
            ));
        }
        let amt = g - l.discount;
        gross_sum = gross_sum
            .checked_add(g)
            .ok_or_else(|| "سرریز محاسبه در جمع ناخالص فاکتور".to_string())?;
        line_disc_sum = line_disc_sum
            .checked_add(l.discount)
            .ok_or_else(|| "سرریز محاسبه در جمع تخفیف ردیف‌ها".to_string())?;
        grosses.push(g);
        base_amounts.push(amt);
    }

    let subtotal = gross_sum - line_disc_sum;
    if header_disc > subtotal {
        return Err("تخفیف کل فاکتور از جمع پس از تخفیف ردیف‌ها بیشتر است".into());
    }

    // سرشکن متناسب تخفیف کل و هزینه اضافی بین ردیف‌ها (باقیمانده روی آخرین ردیف)
    let mut alloc_disc_rem = header_disc;
    let mut alloc_extra_rem = extra;
    let mut vat_sum: i64 = 0;
    let mut out_lines: Vec<InvLineCalc> = Vec::with_capacity(lines.len());
    let last_idx = lines.len() - 1;

    for (i, l) in lines.iter().enumerate() {
        let amt = base_amounts[i];
        let alloc_disc = if subtotal > 0 {
            if i == last_idx {
                alloc_disc_rem
            } else {
                let a = ((header_disc as i128) * (amt as i128) / (subtotal as i128)) as i64;
                alloc_disc_rem -= a;
                a
            }
        } else {
            0
        };
        let alloc_extra = if subtotal > 0 {
            if i == last_idx {
                alloc_extra_rem
            } else {
                let a = ((extra as i128) * (amt as i128) / (subtotal as i128)) as i64;
                alloc_extra_rem -= a;
                a
            }
        } else {
            0
        };
        let taxable = (amt - alloc_disc).max(0);
        let vat = if !l.tax_exempt && vat_rate > 0.0 {
            ((taxable as f64) * vat_rate / 100.0).round() as i64
        } else {
            0
        };
        vat_sum = vat_sum
            .checked_add(vat)
            .ok_or_else(|| "سرریز محاسبه در مالیات ارزش افزوده".to_string())?;
        out_lines.push(InvLineCalc {
            product_id: l.product_id,
            qty_bits_ok: true,
            gross: grosses[i],
            discount: l.discount,
            net_before_hdr_disc: amt,
            alloc_disc,
            alloc_extra,
            vat,
            amount: amt,
        });
    }

    let total = subtotal
        .checked_sub(header_disc)
        .and_then(|v| v.checked_add(extra))
        .and_then(|v| v.checked_add(vat_sum))
        .ok_or_else(|| "سرریز محاسبه در مبلغ قابل پرداخت فاکتور".to_string())?;

    if total < 0 {
        return Err("مبلغ کل فاکتور نمی‌تواند منفی باشد".into());
    }

    Ok(InvTotals {
        gross: gross_sum,
        line_disc: line_disc_sum,
        subtotal,
        header_disc,
        extra,
        vat: vat_sum,
        total,
        lines: out_lines,
    })
}

/// اعتبارسنجی تراز و سلامت ردیف‌های سند حسابداری سمت Rust
pub fn validate_voucher_lines(lines: &[VoucherLineIn]) -> Result<(i64, i64), String> {
    if lines.is_empty() {
        return Err("سند حسابداری باید حداقل یک ردیف داشته باشد".into());
    }
    let mut sum_d: i64 = 0;
    let mut sum_c: i64 = 0;
    for (i, l) in lines.iter().enumerate() {
        if l.account_id <= 0 {
            return Err(format!("حساب ردیف {} نامعتبر است", i + 1));
        }
        if l.debit < 0 || l.credit < 0 {
            return Err(format!(
                "مبلغ بدهکار یا بستانکار در ردیف {} نمی‌تواند منفی باشد",
                i + 1
            ));
        }
        if l.debit == 0 && l.credit == 0 {
            return Err(format!(
                "در ردیف {} حداقل یکی از ستون‌های بدهکار یا بستانکار باید غیرصفر باشد",
                i + 1
            ));
        }
        if l.debit > 0 && l.credit > 0 {
            return Err(format!(
                "ردیف {} نمی‌تواند هم‌زمان هم بدهکار و هم بستانکار باشد",
                i + 1
            ));
        }
        sum_d = sum_d
            .checked_add(l.debit)
            .ok_or_else(|| "سرریز در جمع بدهکار سند".to_string())?;
        sum_c = sum_c
            .checked_add(l.credit)
            .ok_or_else(|| "سرریز در جمع بستانکار سند".to_string())?;
    }
    if sum_d != sum_c {
        return Err(format!(
            "سند تراز نیست؛ جمع بدهکار ({}) با جمع بستانکار ({}) برابر نیست",
            sum_d, sum_c
        ));
    }
    Ok((sum_d, sum_c))
}

/// بررسی باز بودن سال مالی و عبور نکردن از تاریخ قفل دوره سمت سرور (Rust)
pub fn check_period_open(conn: &Connection, date: &str) -> Result<(), String> {
    let d = date.trim();
    if d.len() != 10 {
        return Err(format!("فرمت تاریخ نامعتبر است: {}", d));
    }
    // ۱. بررسی قفل دوره
    if let Ok(lock) =
        conn.query_row("SELECT value FROM settings WHERE key='lock_date'", [], |r| {
            r.get::<_, String>(0)
        })
    {
        let lk = lock.trim();
        if !lk.is_empty() && d <= lk {
            return Err(format!(
                "تاریخ {} در محدوده قفل دوره (تا {}) قرار دارد و قابل ثبت یا ویرایش نیست",
                d, lk
            ));
        }
    }
    // ۲. بررسی سال مالی مرتبط با تاریخ
    let closed: Option<i64> = conn
        .query_row(
            "SELECT closed FROM fiscal_years WHERE ?1 >= start_date AND ?1 <= end_date LIMIT 1",
            [d],
            |r| r.get(0),
        )
        .ok();
    match closed {
        Some(1) => Err(format!("سال مالی مربوط به تاریخ {} بسته شده است", d)),
        Some(_) => Ok(()),
        None => Err(format!(
            "برای تاریخ {} سال مالی فعالی تعریف نشده است",
            d
        )),
    }
}

/// اعتبارسنجی یک عملیات نوشتن در تراکنش `tx` سمت Rust
pub fn guard_tx_op(conn: &Connection, kind: &str, table: &str, row: &serde_json::Map<String, J>) -> Result<(), String> {
    if !matches!(kind, "insert" | "replace" | "update") {
        return Ok(());
    }
    match table {
        "documents" => {
            if let Some(d) = row.get("date").and_then(|v| v.as_str()) {
                check_period_open(conn, d)?;
            }
            if let Some(tot) = row.get("total").and_then(|v| v.as_i64()) {
                if tot < 0 {
                    return Err("مبلغ کل سند نمی‌تواند منفی باشد".into());
                }
            }
            if let Some(disc) = row.get("discount").and_then(|v| v.as_i64()) {
                if disc < 0 {
                    return Err("مبلغ تخفیف سند نمی‌تواند منفی باشد".into());
                }
            }
            if let Some(vat) = row.get("vat").and_then(|v| v.as_i64()) {
                if vat < 0 {
                    return Err("مبلغ ارزش افزوده نمی‌تواند منفی باشد".into());
                }
            }
        }
        "vouchers" => {
            // فقط هنگام ثبت/تغییر تاریخ بررسی می‌شود (نه تغییر status از posted به draft برای حذف/ویرایش؛ خود قفل دوره جلوی تاریخ قفل‌شده را می‌گیرد)
            if let Some(d) = row.get("date").and_then(|v| v.as_str()) {
                check_period_open(conn, d)?;
            }
        }
        "voucher_lines" => {
            let debit = row.get("debit").and_then(|v| v.as_i64()).unwrap_or(0);
            let credit = row.get("credit").and_then(|v| v.as_i64()).unwrap_or(0);
            if debit < 0 || credit < 0 {
                return Err("مبلغ بدهکار یا بستانکار در ردیف سند نمی‌تواند منفی باشد".into());
            }
            if debit > 0 && credit > 0 {
                return Err("یک ردیف سند نمی‌تواند هم‌زمان بدهکار و بستانکار باشد".into());
            }
        }
        "doc_lines" => {
            if let Some(qty) = row.get("qty").and_then(|v| v.as_f64()) {
                if !qty.is_finite() || qty == 0.0 {
                    return Err("تعداد ردیف کالا نمی‌تواند صفر یا نامعتبر باشد".into());
                }
            }
            if let Some(p) = row.get("unit_price").and_then(|v| v.as_i64()) {
                if p < 0 {
                    return Err("قیمت واحد کالا نمی‌تواند منفی باشد".into());
                }
            }
            if let Some(disc) = row.get("discount").and_then(|v| v.as_i64()) {
                if disc < 0 {
                    return Err("تخفیف ردیف کالا نمی‌تواند منفی باشد".into());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// یک ردیف دریافت/پرداخت برای اعتبارسنجی
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PayLineIn {
    pub method: String,
    pub amount: i64,
    #[serde(default)]
    pub treasury_id: Option<i64>,
    #[serde(default)]
    pub cheque_no: Option<String>,
    #[serde(default)]
    pub sayad: Option<String>,
    #[serde(default)]
    pub due_date: Option<String>,
}

/// اعتبارسنجی مشخصات چک (شماره، صیاد ۱۶ رقمی، مبلغ مثبت و تاریخ سررسید)
pub fn validate_cheque(
    direction: &str,
    no: &str,
    amount: i64,
    sayad: Option<&str>,
    due_date: &str,
) -> Result<(), String> {
    if direction != "in" && direction != "out" {
        return Err("جهت چک نامعتبر است (باید دریافتی یا پرداختی باشد)".into());
    }
    if no.trim().is_empty() {
        return Err("شماره چک الزامی است".into());
    }
    if amount <= 0 {
        return Err("مبلغ چک باید بیشتر از صفر باشد".into());
    }
    if let Some(sy) = sayad.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if sy.len() != 16 || !sy.chars().all(|c| c.is_ascii_digit()) {
            return Err("شناسه صیاد باید دقیقاً ۱۶ رقم عددی باشد".into());
        }
    }
    let dd = due_date.trim();
    if dd.len() != 10 {
        return Err("فرمت تاریخ سررسید چک نامعتبر است (مثال: 1405/01/15)".into());
    }
    Ok(())
}

/// اعتبارسنجی ردیف‌های دریافت/پرداخت سمت Rust
pub fn validate_payment(party_id: Option<i64>, pays: &[PayLineIn]) -> Result<i64, String> {
    if pays.is_empty() {
        return Err("حداقل یک ردیف دریافت/پرداخت لازم است".into());
    }
    let mut total: i64 = 0;
    for (i, p) in pays.iter().enumerate() {
        if p.amount <= 0 {
            return Err(format!("مبلغ ردیف {} باید بیشتر از صفر باشد", i + 1));
        }
        match p.method.as_str() {
            "cash" | "pos" | "transfer" => {
                if p.treasury_id.unwrap_or(0) <= 0 {
                    return Err(format!(
                        "برای ردیف {} انتخاب صندوق یا حساب بانکی الزامی است",
                        i + 1
                    ));
                }
            }
            "cheque" => {
                if party_id.unwrap_or(0) <= 0 {
                    return Err("برای ثبت چک، انتخاب طرف‌حساب الزامی است".into());
                }
                validate_cheque(
                    "in",
                    p.cheque_no.as_deref().unwrap_or(""),
                    p.amount,
                    p.sayad.as_deref(),
                    p.due_date.as_deref().unwrap_or(""),
                )?;
            }
            _ => return Err(format!("روش پرداخت ردیف {} نامعتبر است", i + 1)),
        }
        total = total
            .checked_add(p.amount)
            .ok_or_else(|| "سرریز در جمع مبلغ دریافت/پرداخت".to_string())?;
    }
    Ok(total)
}

/// خروجی JSON برای اندپوینت `/api/validate_payment`
pub fn validate_payment_json(body: &J) -> Result<J, String> {
    let party_id = body.get("party_id").and_then(|v| v.as_i64());
    let pays: Vec<PayLineIn> = serde_json::from_value(
        body.get("pays").cloned().unwrap_or_else(|| json!([])),
    )
    .map_err(|_| "ساختار ردیف‌های دریافت/پرداخت نامعتبر است".to_string())?;
    let total = validate_payment(party_id, &pays)?;
    Ok(json!({ "ok": true, "total": total }))
}

/// خروجی JSON برای اندپوینت `/api/validate_cheque`
pub fn validate_cheque_json(body: &J) -> Result<J, String> {
    let dir = body.get("direction").and_then(|v| v.as_str()).unwrap_or("");
    let no = body.get("no").and_then(|v| v.as_str()).unwrap_or("");
    let amount = body.get("amount").and_then(|v| v.as_i64()).unwrap_or(0);
    let sayad = body.get("sayad").and_then(|v| v.as_str());
    let due_date = body.get("due_date").and_then(|v| v.as_str()).unwrap_or("");
    validate_cheque(dir, no, amount, sayad, due_date)?;
    Ok(json!({ "ok": true }))
}

/// خروجی JSON یکپارچه برای اندپوینت `/api/calc_invoice`
pub fn calc_invoice_json(body: &J) -> Result<J, String> {
    let lines: Vec<InvLineIn> = serde_json::from_value(
        body.get("lines").cloned().unwrap_or_else(|| json!([])),
    )
    .map_err(|_| "ساختار ردیف‌های فاکتور نامعتبر است".to_string())?;
    let header_disc = body.get("discount").and_then(|v| v.as_i64()).unwrap_or(0);
    let extra = body.get("extra").and_then(|v| v.as_i64()).unwrap_or(0);
    let vat_rate = body.get("vat_rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let res = calc_invoice(&lines, header_disc, extra, vat_rate)?;
    serde_json::to_value(res).map_err(|e| e.to_string())
}

/// لایه موجودی FIFO (اولین صادره از اولین وارده) بر اساس استاندارد حسابداری شماره ۸ / IAS 2
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct FifoLayer {
    pub qty: f64,
    pub value: i64,
}

/// محاسبه دقیق بهای تمام‌شده خروج کالا به روش FIFO با حفظ باقیمانده گرد کردن روی آخرین واحد هر لایه
pub fn fifo_consume(layers: &mut Vec<FifoLayer>, qty: f64, fallback_unit_price: i64) -> i64 {
    let mut need = qty;
    let mut cost: i64 = 0;
    while need > 1e-7 && !layers.is_empty() {
        if layers[0].qty <= 1e-7 {
            layers.remove(0);
            continue;
        }
        let take = need.min(layers[0].qty);
        let tv = if take >= layers[0].qty - 1e-7 {
            layers[0].value
        } else {
            ((layers[0].value as f64) * take / layers[0].qty).round() as i64
        };
        layers[0].qty -= take;
        layers[0].value -= tv;
        cost += tv;
        need -= take;
        if layers[0].qty <= 1e-7 {
            layers.remove(0);
        }
    }
    if need > 1e-7 {
        cost += (need * (fallback_unit_price as f64)).round() as i64;
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_consume_multi_layer_exact_no_drift() {
        let mut layers = vec![
            FifoLayer { qty: 10.0, value: 100_000 }, // @ 10,000
            FifoLayer { qty: 10.0, value: 200_000 }, // @ 20,000
            FifoLayer { qty: 5.0, value: 150_000 },  // @ 30,000
        ];
        // Sell 14 -> 10 from layer1 (100,000) + 4 from layer2 (80,000) = 180,000
        let c1 = fifo_consume(&mut layers, 14.0, 0);
        assert_eq!(c1, 180_000);
        assert_eq!(layers.len(), 2);
        // Sell remaining 11 -> 6 from layer2 (120,000) + 5 from layer3 (150,000) = 270,000
        let c2 = fifo_consume(&mut layers, 11.0, 0);
        assert_eq!(c2, 270_000);
        assert_eq!(c1 + c2, 450_000);
        assert!(layers.is_empty());
    }

    #[test]
    fn calc_invoice_handles_multi_price_same_product_and_vat() {
        let lines = vec![
            InvLineIn {
                product_id: 10,
                qty: 300.0,
                unit_price: 5000,
                discount: 0,
                tax_exempt: false,
                description: None,
            },
            InvLineIn {
                product_id: 10,
                qty: 100.0,
                unit_price: 6000,
                discount: 100_000,
                tax_exempt: false,
                description: None,
            },
        ];
        let res = calc_invoice(&lines, 200_000, 50_000, 10.0).unwrap();
        assert_eq!(res.gross, 2_100_000);
        assert_eq!(res.line_disc, 100_000);
        assert_eq!(res.subtotal, 2_000_000);
        assert_eq!(res.header_disc, 200_000);
        assert_eq!(res.extra, 50_000);
        // taxable = 2,000,000 - 200,000 = 1,800,000 -> VAT 10% = 180,000
        assert_eq!(res.vat, 180_000);
        assert_eq!(res.total, 2_030_000);
    }

    #[test]
    fn calc_invoice_rejects_excess_discount_and_negative_qty() {
        let bad_disc = vec![InvLineIn {
            product_id: 1,
            qty: 1.0,
            unit_price: 100,
            discount: 150,
            tax_exempt: false,
            description: None,
        }];
        assert!(calc_invoice(&bad_disc, 0, 0, 0.0).is_err());

        let bad_qty = vec![InvLineIn {
            product_id: 1,
            qty: 0.0,
            unit_price: 100,
            discount: 0,
            tax_exempt: false,
            description: None,
        }];
        assert!(calc_invoice(&bad_qty, 0, 0, 0.0).is_err());
    }

    #[test]
    fn validate_voucher_lines_enforces_balance_and_single_side() {
        let ok_lines = vec![
            VoucherLineIn { account_id: 1, debit: 500, credit: 0, party_id: None, bank_id: None, sub_id: None },
            VoucherLineIn { account_id: 2, debit: 0, credit: 500, party_id: None, bank_id: None, sub_id: None },
        ];
        assert_eq!(validate_voucher_lines(&ok_lines).unwrap(), (500, 500));

        let unbal = vec![
            VoucherLineIn { account_id: 1, debit: 500, credit: 0, party_id: None, bank_id: None, sub_id: None },
            VoucherLineIn { account_id: 2, debit: 0, credit: 400, party_id: None, bank_id: None, sub_id: None },
        ];
        assert!(validate_voucher_lines(&unbal).is_err());

        let both = vec![
            VoucherLineIn { account_id: 1, debit: 100, credit: 100, party_id: None, bank_id: None, sub_id: None },
        ];
        assert!(validate_voucher_lines(&both).is_err());
    }

    #[test]
    fn check_period_open_enforces_lock_and_closed_year() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE fiscal_years(id INTEGER PRIMARY KEY, start_date TEXT, end_date TEXT, closed INTEGER);
             INSERT INTO settings VALUES('lock_date','1405/01/15');
             INSERT INTO fiscal_years VALUES(1,'1404/01/01','1404/12/29',1);
             INSERT INTO fiscal_years VALUES(2,'1405/01/01','1405/12/29',0);",
        ).unwrap();
        assert!(check_period_open(&conn, "1404/05/01").is_err()); // locked & closed
        assert!(check_period_open(&conn, "1405/01/10").is_err()); // locked
        assert!(check_period_open(&conn, "1405/01/20").is_ok());  // open
        assert!(check_period_open(&conn, "1406/01/01").is_err()); // no fiscal year
    }

    #[test]
    fn validate_payment_and_cheque_rules() {
        let cash = vec![PayLineIn {
            method: "cash".into(),
            amount: 250_000,
            treasury_id: Some(1),
            cheque_no: None,
            sayad: None,
            due_date: None,
        }];
        assert_eq!(validate_payment(Some(1), &cash).unwrap(), 250_000);
        assert!(validate_cheque("in", "12345", 500_000, Some("1234567890123456"), "1405/03/15").is_ok());
        assert!(validate_cheque("in", "12345", 500_000, Some("12345"), "1405/03/15").is_err()); // bad sayad
        assert!(validate_cheque("in", "", 500_000, None, "1405/03/15").is_err()); // empty no
        assert!(validate_cheque("in", "12345", 0, None, "1405/03/15").is_err()); // zero amount
        assert!(validate_payment(None, &[PayLineIn {
            method: "cheque".into(),
            amount: 100_000,
            treasury_id: None,
            cheque_no: Some("999".into()),
            sayad: None,
            due_date: Some("1405/02/01".into()),
        }]).is_err()); // cheque requires party_id
    }
}
