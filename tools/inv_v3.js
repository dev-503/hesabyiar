/* ============================= فاکتور — محیط کاری حرفه\u200cای (دو پانل) ============================= */
async function invForm(kind, id, done) {
  var isSale = kind === "sale" || kind === "sret", isBuy = kind === "buy" || kind === "bret";
  var d = { date: defDate(), warehouse_id: whOpts()[0] ? whOpts()[0][0] : "", discount: 0, extra: 0, due_date: "", ref: "", description: "", party_id: "", lines: [] };
  var meta = {}, plabel = "", vatOn = true;
  if (id) {
    var doc = await Q1("SELECT d.*,p.name pname FROM documents d LEFT JOIN parties p ON p.id=d.party_id WHERE d.id=?", [id]);
    if (!doc) throw new Error("یافت نشد");
    var ls = await Q("SELECT l.*,p.name pname,p.code pcode,p.unit FROM doc_lines l JOIN products p ON p.id=l.product_id WHERE l.doc_id=? ORDER BY l.row_no", [id]);
    d = Object.assign(d, doc); plabel = doc.pname || ""; vatOn = doc.vat > 0 || !(+S.cfg.vat_rate);
    d.lines = ls.map(function (l) { return { product_id: l.product_id, name: l.pname, code: l.pcode, unit: l.unit, qty: l.qty, unit_price: l.unit_price, discount: l.discount, description: l.description || "" }; });
    meta = {}; (await Q("SELECT key,value FROM doc_meta WHERE doc_id=?", [id])).forEach(function (r) { meta[r.key] = r.value; });
  }
  if (!d.lines.length) d.lines.push({ product_id: "", name: "", code: "", unit: "", qty: 1, unit_price: 0, discount: 0, description: "" });
  var L = d.lines, ptype = isSale ? ["customer", "both"] : ["supplier", "both"], pm = {};
  var rate = +S.cfg.vat_rate || 0;
  var invNo = id ? fa(d.no) : fa((+(await QV("SELECT COALESCE(MAX(no),0)+1 FROM documents WHERE kind=? AND year_id=?", [kind, S.year.id])) || 1));
  var catalog = [];

  var body =
    '<div class="iw">' +
    '<div class="iw-bar">' +
    '<div class="iw-bar-l">' +
    '<button class="iwic" id="ib_new" title="جدید (F4)">' + ico("plus") + '</button>' +
    '<button class="iwic" id="ib_print" title="چاپ (F8)">' + ico("ledger") + '</button>' +
    '<button class="iwic" id="ib_save" title="ذخیره (F3)">' + ico("home") + '</button>' +
    '<button class="iwic" id="ib_list" title="لیست فاکتورها (F6)">' + ico("cart") + '</button>' +
    '<span class="iwsep"></span><button class="iwic" id="ib_cancel" title="بستن (Esc)">' + ico("logout") + '</button>' +
    '</div>' +
    '<div class="iw-bar-t">' + ico("cart") + '<b>' + (id ? "ویرایش " : "") + KIND[kind] + '</b><span class="iw-no">#' + invNo + '</span></div>' +
    '</div>' +

    '<div class="iw-body">' +
    '<div class="iw-main">' +

    '<div class="iw-head">' +
    '<div class="iw-f"><label>شماره</label><div class="iw-box">' + invNo + '</div></div>' +
    '<div class="iw-f"><label>مشتری <i class="req">*</i></label><div class="iw-inp">' + combo("i_party", partySrc(ptype), d.party_id, "جستجو...", function (v) { partyBalNote(v, "i_bal"); }, plabel) + '<button class="iw-plus" id="i_np">+</button></div><span class="sub" id="i_party_sub">مشتریان واقعی</span></div>' +
    '<div class="iw-f"><label>عنوان <i class="req">*</i></label><input class="inp" id="i_desc" value="' + esc(d.description || "") + '" placeholder="عنوان فاکتور"></div>' +
    '<div class="iw-f"><label>تراز ویل</label><div class="iw-box mut sm" id="i_bal">—</div></div>' +
    '<div class="iw-f"><label>تاریخ سررسید</label><input class="inp" id="i_due" value="' + jd(d.due_date || "") + '" placeholder="۱۴۰۵/۰۱/۰۱" maxlength="10"></div>' +
    '<div class="iw-f"><label>تاریخ</label><div class="iw-inp"><input class="inp" id="i_date" value="' + jd(d.date) + '" maxlength="10"><span class="iw-cal">' + ico("calendar") + '</span></div></div>' +
    '<div class="iw-f"><label>ارجاع</label><input class="inp" id="i_ref" value="' + esc(d.ref || "") + '"></div>' +
    '<div class="iw-f"><label>پروژه</label><input class="inp" id="i_settle" value="' + esc(meta.settlement || "") + '" placeholder="پروژه"></div>' +
    '<div class="iw-f"><label>انبار</label><div class="iw-inp"><select class="inp" id="i_wh">' + whOpts().map(function (w) { return '<option value="' + w[0] + '"' + (String(w[0]) === String(d.warehouse_id) ? " selected" : "") + '>' + esc(w[1]) + '</option>'; }).join("") + '</select><button class="iw-plus" id="i_addwh">+</button><button class="iw-minus" id="i_rmwh">×</button></div></div>' +
    '</div>' +

    '<div class="iw-lines"><table class="iw-tbl"><thead><tr>' +
    '<th style="width:34px"></th><th>کالا</th><th style="width:70px">واحد</th><th style="width:130px">انبار</th><th style="width:80px">تعداد</th><th style="width:130px">مبلغ واحد</th><th style="width:140px">مبلغ کل</th>' +
    '</tr></thead><tbody id="i_rows"></tbody></table></div>' +

    '<div class="iw-tools">' +
    '<button class="iwbtn red" data-panel="disc">' + ico("chart") + 'تخفیف %</button>' +
    '<button class="iwbtn red" data-panel="tax">' + ico("ledger") + 'مالیات</button>' +
    '<button class="iwbtn orange" data-panel="trans">' + ico("box") + 'حواله انبار</button>' +
    '<button class="iwbtn blue" data-panel="notes">' + ico("ledger") + 'توضیحات</button>' +
    '<button class="iwbtn blue" data-panel="ship">' + ico("box") + 'حمل و نقل</button>' +
    '<button class="iwbtn blue" data-panel="pay">' + ico("wallet") + 'پرداخت</button>' +
    '<button class="iwbtn blue" id="ib_more">... سایر</button>' +
    '</div>' +

    '<div class="iw-panels">' +
    '<div class="iw-panel" data-p="disc"><div class="form" style="--c:4">' + money("i_disc", "تخفیف کل (" + MU() + ")", Mv(d.discount)) + '<div class="mut sm" style="grid-column:span 3">تخفیف هر ردیف را در ستون مبلغ واحد/تخفیف جدول وارد کنید.</div></div></div>' +
    '<div class="iw-panel" data-p="tax"><div class="form" style="--c:4">' + (rate ? F("i_vat", "اعمال ارزش افزوده " + fa(rate) + "٪", vatOn, { type: "check" }) : '<div class="mut sm">نرخ ارزش افزوده در تنظیمات صفر است.</div>') + '<div class="mut sm" id="i_vat_info" style="grid-column:span 3"></div></div></div>' +
    '<div class="iw-panel" data-p="trans"><div class="form" style="--c:4">' + (isBuy ? money("i_extra", "هزینه حمل/گمرک (" + MU() + ")", Mv(d.extra)) : '<div class="mut sm">حواله انبار پس از ذخیره فاکتور ثبت می\u200cشود.</div>') + '</div></div>' +
    '<div class="iw-panel" data-p="notes"><div class="form" style="--c:2">' + F("i_note", "توضیحات فاکتور", meta.shipping || d.description || "", { type: "area", rows: 2, cls: "full" }) + '</div></div>' +
    '<div class="iw-panel" data-p="ship"><div class="form" style="--c:4">' + F("i_ship", "شرایط حمل", meta.shipping || "") + F("i_terms", "شرایط پرداخت", meta.payment_terms || "") + F("i_pre", "پیش\u200cpرداخت (" + MU() + ")", Mv(+meta.prepayment || 0)) + F("i_due2", "تاریخ سررسید تسویه", "", { type: "date" }) + '</div></div>' +
    '<div class="iw-panel" data-p="pay"><div class="form" style="--c:4">' + money("i_cash", "پرداخت نقد (" + MU() + ")", 0) + money("i_cheque", "چک / حواله (" + MU() + ")", 0) + '<div class="fld"><label>باقیمانده (' + MU() + ')</label><input class="inp num ltr" id="i_rest" disabled value="0"></div>' + (isSale ? F("i_pre_rc", "پیش\u200cpرداخت به\u200cعنوان سند دریافت ثبت شود", false, { type: "check" }) : "") + '</div></div>' +
    '</div>' +

    '<div class="iw-sum"><div class="iw-count">تعداد <b id="i_count">۰</b></div><div class="sp"></div>' +
    '<div class="iw-tots" id="i_tot"></div>' +
    '<div class="iw-grand"><span>مبلغ کل</span><b id="i_grand">۰</b></div></div>' +
    '<div class="iw-words" id="i_words"></div>' +
    '<div class="iw-bottom"><button class="btn" id="ib_del">حذف <kbd>F7</kbd></button><button class="btn" id="ib_profit">سود فاکتور <kbd>F11</kbd></button><button class="btn" id="ib_voucher">سند حسابداری <kbd>F10</kbd></button><span class="sp"></span><button class="btn" id="ib_temp">فاکتور موقت <kbd>F5</kbd></button><button class="btn pri" id="ib_save2">ذخیره و صدور سند <kbd>F3</kbd></button></div>' +

    '</div>' +

    '<aside class="iw-cat">' +
    '<div class="iw-cat-tabs"><button class="on">دسترسی سریع</button><button>پرفروش\u200cها</button><button>همه کالاها</button></div>' +
    '<div class="iw-cat-search">' + ico("user") + '<input class="inp" id="cat_q" placeholder="جستجو..." autocomplete="off"></div>' +
    '<div class="iw-cat-list" id="cat_list"></div>' +
    '</aside>' +
    '</div></div>';

  var dlgEl = formDlg(KIND[kind], body, async function () {
    var date = dateOk("i_date"), dueRaw = dateVal("i_due");
    var lines = L.filter(function (l) { return l.product_id; }).map(function (l) {
      return { product_id: +l.product_id, qty: +l.qty, unit_price: R(l.unit_price), discount: R(l.discount), description: l.description || null };
    });
    lines.forEach(function (l) { if (!(l.qty > 0)) throw new Error("مقدار هر ردیف باید بیشتر از صفر باشد"); if (l.discount > R(l.qty * l.unit_price)) throw new Error("تخفیف ردیف از مبلغ بیشتر است"); });
    if (!lines.length) throw new Error("حداقل یک قلم کالا لازم است");
    var ship = gv("i_note") || gv("i_ship");
    var f = { date: date, party_id: +gv("i_party") || null, warehouse_id: +gv("i_wh"), discount: Min("i_disc"), extra: isBuy ? Min("i_extra") : 0, due_date: dueRaw && validJ(dueRaw) ? dueRaw : null, ref: gv("i_ref"), description: gv("i_desc") || ship, lines: lines, vat_on: rate ? $("#i_vat") && $("#i_vat").checked : false };
    var B = await buildInvoice(kind, f, id);
    if (B.calc.total < 0) throw new Error("جمع فاکتور منفی است");
    if (kind === "sale" && f.party_id && !id) {
      var lim = await QV("SELECT credit_limit FROM parties WHERE id=?", [f.party_id]);
      if (lim > 0) { var bal = await QV("SELECT COALESCE(SUM(b.debit-b.credit),0) FROM bal_summary b JOIN accounts a ON a.id=b.account_id AND a.stmt=1 WHERE b.party_id=? AND b.year_id=?", [f.party_id, S.year.id]); if (bal + B.calc.total > lim && !(await askYes("مانده مشتری (" + M(bal + B.calc.total) + " " + MU() + ") از سقف اعتبار (" + M(lim) + ") بیشتر می\u200cشود. ادامه می\u200cدهید؟"))) throw new Error("ثبت لغو شد"); }
    }
    var nid = await saveDocument(B, id, stockScope());
    var mkv = { shipping: ship, payment_terms: gv("i_terms"), prepayment: Mv(Min("i_pre")), settlement: gv("i_settle") };
    var mops = Object.keys(mkv).filter(function (k) { return mkv[k]; }).map(function (k) { return { op: "replace", table: "doc_meta", row: { doc_id: nid, key: k, value: mkv[k] } }; });
    if (mops.length) await TX(mops);
    if (isSale && !id && $("#i_pre_rc") && $("#i_pre_rc").checked && Min("i_pre") > 0) {
      var tre = S.tre.filter(function (t) { return t.active; })[0]; if (!tre) throw new Error("صندوق/بانکی برای پیش\u200cpرداخت یافت نشد");
      await saveDocument(buildTreasury("rc", { date: date, party_id: f.party_id, pays: [{ method: "cash", treasury_id: tre.id, amount: Min("i_pre") }], description: "پیش\u200cpرداخت فاکتور " + invNo, ref: f.ref }), null, "");
    }
    toast("فاکتور ثبت و سند حسابداری صادر شد"); if (done) done(); if (!id) setTimeout(function () { viewDoc(nid, done); }, 50);
  }, { cls: "xw inv", saveLabel: "ذخیره" });

  /* ---------- محاسبات ---------- */
  function calcRest() {
    var lines = L.filter(function (l) { return l.product_id; }).map(function (l) { return { product_id: l.product_id, qty: +l.qty || 0, unit_price: R(l.unit_price), discount: R(l.discount) }; });
    var c = calcInv(lines, Min("i_disc"), isBuy ? Min("i_extra") : 0, (rate && $("#i_vat") && $("#i_vat").checked) ? rate : 0, pm);
    var rest = $("#i_rest"); if (rest) rest.value = Mv(Math.max(0, c.total - Min("i_cash") - Min("i_cheque")));
    var g = $("#i_grand"); if (g) g.textContent = M(c.total) + " " + MU();
    var inf = $("#i_vat_info"); if (inf) inf.textContent = "مالیات محاسبه\u200cشده: " + M(c.vat) + " " + MU();
  }
  function recalc() {
    var lines = L.map(function (l) { return { product_id: l.product_id, qty: +l.qty || 0, unit_price: R(l.unit_price), discount: R(l.discount) }; }).filter(function (l) { return l.product_id; });
    var c = calcInv(lines, Min("i_disc"), isBuy ? Min("i_extra") : 0, (rate && $("#i_vat") && $("#i_vat").checked) ? rate : 0, pm);
    $("#i_tot").innerHTML = '<div><span>جمع:</span> ' + M(c.subtotal) + '</div><div><span>تخفیف:</span> ' + M(c.discount) + '</div>' + (isBuy ? '<div><span>حمل:</span> ' + M(c.extra) + '</div>' : "") + '<div><span>مالیات:</span> ' + M(c.vat) + '</div>';
    $("#i_count").textContent = fa(L.filter(function (l) { return l.product_id; }).reduce(function (a, l) { return a + (+l.qty || 0); }, 0));
    $("#i_words").textContent = c.total > 0 ? "مبلغ به حروف: " + words(c.total / UN(), MU()) : "";
    $$("tr[data-r]", dlgEl).forEach(function (tr) { var l = L[+tr.dataset.r]; var a = tr.querySelector("[data-amt]"); if (a) a.textContent = M(R(l.qty * l.unit_price) - R(l.discount)); });
    calcRest();
  }
  async function loadPM() { var ids = L.map(function (l) { return l.product_id; }).filter(Boolean); pm = Object.assign(pm, await productMap(ids)); }
  function whName(id) { var w = S.wh.filter(function (x) { return String(x.id) === String(id); })[0]; return w ? w.name : "—"; }
  function drawRows() {
    $("#i_rows").innerHTML = L.map(function (l, i) {
      return '<tr data-r="' + i + '"><td><button class="iw-del" data-del="' + i + '">' + ico("logout") + '</button></td>' +
        '<td>' + combo("i_p" + i, productSrc(), l.product_id, "کالا...", function (v) { pickProduct(i, v); }, l.name) + '</td>' +
        '<td class="mut sm">' + esc(l.unit || "") + '</td>' +
        '<td><select class="inp iw-whsel" data-i="' + i + '" data-f="warehouse_id">' + whOpts().map(function (w) { return '<option value="' + w[0] + '"' + (String(w[0]) === String(l.warehouse_id || d.warehouse_id) ? " selected" : "") + '>' + esc(w[1]) + '</option>'; }).join("") + '</select></td>' +
        '<td><input class="inp num" data-i="' + i + '" data-f="qty" value="' + esc(l.qty) + '" style="width:70px"></td>' +
        '<td><input class="inp num ltr" data-m="1" data-i="' + i + '" data-f="unit_price" value="' + esc(Mv(l.unit_price)) + '"></td>' +
        '<td class="n" data-amt></td></tr>';
    }).join("");
    $$("[data-del]", dlgEl).forEach(function (b) { b.onclick = function () { if (L.length > 1) { L.splice(+b.dataset.del, 1); drawRows(); } }; });
    $$(".iw-whsel", dlgEl).forEach(function (s) { s.onchange = function () { L[+s.dataset.i].warehouse_id = s.value; }; });
    recalc();
  }
  async function pickProduct(i, pid) {
    var p = (await productMap([+pid]))[pid]; if (!p) return;
    pm[pid] = p; var l = L[i]; l.product_id = +pid; l.name = p.name; l.code = p.code; l.unit = p.unit; l.warehouse_id = l.warehouse_id || d.warehouse_id;
    l.unit_price = isSale ? p.sell_price : p.buy_price;
    var row = dlgEl.querySelector('tr[data-r="' + i + '"]');
    if (row) { var pi = row.querySelector('[data-f="unit_price"]'); if (pi) pi.value = Mv(l.unit_price); }
    recalc();
  }

  /* ---------- کاتالوگ کالا ---------- */
  async function loadCatalog(q) {
    var wh = +gv("i_wh") || 0;
    var w = ["p.active=1"], p = [];
    if (q) { w.push("(p.name LIKE ? OR p.code LIKE ?)"); p.push("%" + en(q) + "%", "%" + en(q) + "%"); }
    catalog = await Q("SELECT p.id,p.name,p.code,p.unit,p.sell_price,p.buy_price,COALESCE((SELECT SUM(qty) FROM stock_bal WHERE product_id=p.id AND warehouse_id=?),0) qty FROM products p WHERE " + w.join(" AND ") + " ORDER BY p.name LIMIT 100", [wh].concat(p));
    renderCatalog();
  }
  function renderCatalog() {
    var box = $("#cat_list"); if (!box) return;
    if (!catalog.length) { box.innerHTML = '<div class="empty" style="padding:20px">کالایی یافت نشد</div>'; return; }
    box.innerHTML = catalog.map(function (p, i) {
      var price = isSale ? p.sell_price : p.buy_price, inDoc = L.some(function (l) { return +l.product_id === p.id; });
      var col = ["#e8f4f8", "#eef7ee", "#fdf3e7", "#f4eef8"][i % 4];
      return '<div class="icard' + (inDoc ? " in" : "") + '" data-pid="' + p.id + '">' +
        '<div class="ic-thumb" style="background:' + col + '">' + ico("box") + '</div>' +
        '<div class="ic-info"><div class="ic-name">' + esc(p.name) + '</div><div class="ic-meta">کد: ' + fa(p.code) + ' · انبار: ' + esc(whName(gv("i_wh"))) + '</div>' +
        '<div class="ic-tags"><span class="ic-price">' + M(price) + ' ' + MU() + '</span><span class="ic-unit">' + esc(p.unit || "عدد") + ' ' + fa(p.qty) + '</span></div></div>' +
        '<span class="ic-num">' + fa(i + 1) + '</span><button class="ic-x" data-rm="' + p.id + '">' + ico("logout") + '</button></div>';
    }).join("");
    $$(".icard", box).forEach(function (c) {
      c.onclick = function (e) { if (e.target.closest("[data-rm]")) return; addCatalogProduct(+c.dataset.pid); };
    });
    $$("[data-rm]", box).forEach(function (b) { b.onclick = function (e) { e.stopPropagation(); removeLine(+b.dataset.rm); }; });
  }
  function addCatalogProduct(pid) {
    var p = catalog.filter(function (x) { return x.id === pid; })[0] || {}; pm[pid] = p;
    var ex = L.filter(function (l) { return +l.product_id === pid; })[0];
    if (ex) ex.qty = +ex.qty + 1;
    else {
      var empty = L.filter(function (l) { return !l.product_id; })[0];
      var row = { product_id: pid, name: p.name, code: p.code, unit: p.unit, qty: 1, unit_price: isSale ? p.sell_price : p.buy_price, discount: 0, warehouse_id: +gv("i_wh") || "" };
      if (empty) Object.assign(empty, row); else L.push(row);
    }
    drawRows(); renderCatalog();
  }
  function removeLine(pid) {
    var idx = -1; L.forEach(function (l, i) { if (+l.product_id === pid && idx < 0) idx = i; });
    if (idx >= 0) { L.splice(idx, 1); if (!L.length) L.push({ product_id: "", name: "", code: "", unit: "", qty: 1, unit_price: 0, discount: 0 }); }
    drawRows(); renderCatalog();
  }

  /* ---------- رویدادها ---------- */
  dlgEl.addEventListener("input", function (e) {
    var t = e.target, i = t.dataset && t.dataset.i;
    if (t.id === "cat_q") { loadCatalog(t.value); return; }
    if (i != null) { var f = t.dataset.f; L[+i][f] = (f === "qty") ? NI(t.value) : (f === "unit_price" || f === "discount") ? R(NI(t.value) * UN()) : t.value; recalc(); return; }
    if (["i_disc", "i_extra", "i_cash", "i_cheque"].indexOf(t.id) >= 0) recalc();
  });
  dlgEl.addEventListener("change", function (e) { if (e.target.id === "i_vat") recalc(); if (e.target.id === "i_wh") loadCatalog(gv("cat_q")); });
  $$(".iwbtn[data-panel]", dlgEl).forEach(function (b) { b.onclick = function () {
    var pn = b.dataset.panel;
    $$(".iw-panel", dlgEl).forEach(function (p) { p.classList.toggle("on", p.dataset.p === pn && !p.classList.contains("on")); });
    $$(".iwbtn[data-panel]", dlgEl).forEach(function (x) { x.classList.toggle("act", x === b && x.classList.contains("act") === false); });
  }; });
  $("#ib_more").onclick = function () { $$(".iw-panel", dlgEl).forEach(function (p) { p.classList.add("on"); }); };
  $("#i_np").onclick = function () { insQuickParty(function (pid, name) { var cb = $("#cb_i_party"); if (cb) { cb.children[0].value = pid; cb.children[1].value = name; cb.children[0].dispatchEvent(new Event("change", { bubbles: true })); } partyBalNote(pid, "i_bal"); }); };
  $("#i_addwh").onclick = function () { toast("برای تعریف انبار جدید به «تنظیمات پایه ← انبارها» بروید"); };
  $("#i_rmwh").onclick = function () { toast("انبار را از لیست تغییر دهید"); };
  $("#ib_save2").onclick = function () { dlgEl.querySelector("[data-save]").click(); };
  $("#ib_save").onclick = function () { dlgEl.querySelector("[data-save]").click(); };
  $("#ib_new").onclick = function () { closeDlg(dlgEl); docForm(kind, null, done); };
  $("#ib_print").onclick = function () { toast("پس از ذخیره، فاکتور قابل چاپ است"); };
  $("#ib_list").onclick = function () { closeDlg(dlgEl); go(kind); };
  $("#ib_cancel").onclick = function () { closeDlg(dlgEl); };
  $("#ib_del").onclick = function () { if (id) { closeDlg(dlgEl); confirmBox("فاکتور شماره " + fa(d.no) + " حذف شود؟", async function () { await deleteDocument(id, stockScope()); toast("حذف شد"); if (done) done(); }, true); } else toast("فاکتور هنوز ذخیره نشده است", true); };
  $("#ib_profit").onclick = function () { toast("سود فاکتور در گزارش «صورت سود و زیان» قابل مشاهده است"); };
  $("#ib_voucher").onclick = function () { toast("پس از ذخیره، سند حسابداری صادر می\u200cشود"); };
  $("#ib_temp").onclick = function () { toast("فاکتور موقت: اطلاعاتی ذخیره نشد", true); };
  dlgEl.addEventListener("keydown", function (e) {
    var k = e.key, tag = (e.target.tagName || "").toLowerCase();
    if (tag === "input" && ["F3","F4","F6","F8","F9","Escape"].indexOf(k) < 0) return;
    var h = { F3: "#ib_save2", F4: "#ib_new", F5: "#ib_temp", F6: "#ib_list", F7: "#ib_del", F8: "#ib_print", F9: "#ib_save" };
    if (h[k]) { e.preventDefault(); var el = $(h[k], dlgEl); if (el) el.click(); }
    else if (k === "Escape") { e.preventDefault(); closeDlg(dlgEl); }
  }, true);

  await loadPM(); drawRows(); if (d.party_id) partyBalNote(d.party_id, "i_bal"); await loadCatalog(""); recalc();
}
