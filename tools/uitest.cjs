/* آزمون رابط کاربری با jsdom: راه‌اندازی، حقوق و دستمزد، شرکا و سهام.
 * پیش‌نیاز: یک سرور hesabyar با دیتابیس خالی روی BASE (پیش‌فرض http://127.0.0.1:47843)
 * اجرا:  node tools/uitest.cjs
 */
'use strict';
const fs = require('fs');
const path = require('path');
const { JSDOM } = require('./node_modules/jsdom');

const BASE = process.env.HESABYAR_TEST_BASE || 'http://127.0.0.1:47843';
const HTML = fs.readFileSync(path.join(__dirname, '..', 'ui', 'index.html'), 'utf8');

const errors = [];
const ok = [];
function check(name, cond, extra) {
  if (cond) { ok.push(name); console.log('PASS ' + name); }
  else { errors.push(name + (extra ? ' :: ' + extra : '')); console.log('FAIL ' + name + (extra ? ' :: ' + extra : '')); }
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(fn, ms = 8000, label = '') {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try { const v = fn(); if (v) return v; } catch (e) { }
    await sleep(50);
  }
  throw new Error('timeout waiting for ' + label);
}

// پیام‌های خطای رابط (توست قرمز) را جمع می‌کند تا علت واقعی شکست دیده شود
function badToasts(doc) {
  return Array.from(doc.querySelectorAll('.toast.bad')).map((e) => e.textContent.trim());
}
async function settle(doc, ms = 1200) {
  await sleep(ms);
  const t = badToasts(doc);
  if (t.length) throw new Error('UI error: ' + t.join(' / '));
}

(async () => {
  const dom = new JSDOM(HTML, {
    url: BASE + '/',
    runScripts: 'dangerously',
    pretendToBeVisual: true,
    beforeParse(win) {
      win.fetch = (input, init) => {
        const url = typeof input === 'string' ? new URL(input, BASE).href : input;
        return fetch(url, init);
      };
      win.print = () => { };
      win.Element.prototype.scrollIntoView = function () { };
      win.addEventListener('error', (e) => errors.push('window error: ' + (e.message || e.type)));
    }
  });
  const win = dom.window, doc = win.document;
  const $ = (s) => doc.querySelector(s);
  const $$ = (s) => Array.from(doc.querySelectorAll(s));
  const setVal = (id, v) => { const el = doc.getElementById(id); if (!el) throw new Error('no #' + id); el.value = v; el.dispatchEvent(new win.Event('input', { bubbles: true })); };
  const click = (elOrSel) => { const el = typeof elOrSel === 'string' ? $(elOrSel) : elOrSel; if (!el) throw new Error('no element ' + elOrSel); el.click(); };

  try {
    // ---------- setup ----------
    await waitFor(() => doc.getElementById('sgo'), 15000, 'setup page');
    `  `;
    setVal('sn', 'مدیر آزمون');
    setVal('su', 'admin');
    setVal('sp', 'secret123');
    setVal('sc', 'شرکت آزمون');
    click('#sgo');
    await waitFor(() => doc.querySelector('#app aside a.nav'), 15000, 'app shell');
    check('setup + shell', true);

    // ---------- payroll: employee ----------
    click('a.nav[data-p="payroll"]');
    await waitFor(() => doc.getElementById('enew'), 10000, 'payroll page');
    check('payroll page rendered', !!$('#ptb'));
    click('#enew');
    await waitFor(() => $('[data-save]'), 10000, 'employee dialog');
    setVal('e_name', 'کارمند آزمون');
    setVal('e_base', '12000000');
    setVal('e_hous', '900000');
    setVal('e_food', '1100000');
    click('[data-save]');
    await settle(doc, 1500);
    await waitFor(() => /کارمند آزمون/.test(doc.body.textContent), 10000, 'employee row');
    check('employee created via UI', true);

    // ---------- payroll: run ----------
    const tabs = $$('#ptb button');
    check('payroll tabs count', tabs.length >= 2, tabs.length);
    click(tabs[1]);
    await waitFor(() => doc.getElementById('rnew'), 10000, 'runs tab');
    click('#rnew');
    await waitFor(() => $('[data-save]') && doc.getElementById('pr0_d'), 10000, 'run form');
    click('[data-save]');
    await settle(doc, 1800);
    await waitFor(() => $$('#gr [data-a="p"]').length > 0, 10000, 'run row with pay button');
    check('payroll run created via UI', true);
    // payment
    const payBtn = $$('#gr [data-a="p"]')[0];
    if (payBtn) {
      click(payBtn);
      await waitFor(() => $('[data-ok]'), 8000, 'pay dialog');
      const sel = doc.getElementById('pp_t'); if (sel) setVal('pp_t', sel.options[1].value);
      click('[data-ok]');
      await settle(doc, 1500);
      await waitFor(() => /پرداخت‌شده/.test(doc.body.textContent), 12000, 'paid badge');
      check('payroll paid via UI', true);
    } else check('payroll pay button', false, 'not found');

    // ---------- shares: shareholder ----------
    click('a.nav[data-p="shares"]');
    await waitFor(() => doc.getElementById('shnew'), 10000, 'shares page');
    click('#shnew');
    await waitFor(() => $('[data-save]'), 8000, 'shareholder dialog');
    setVal('sh_name', 'شریک آزمون');
    click('[data-save]');
    await settle(doc, 1800);
    await waitFor(() => /شریک آزمون/.test(doc.body.textContent), 10000, 'shareholder row');
    check('shareholder created via UI', true);

    // ---------- shares: issue ----------
    click($$('#shtb button')[1]);
    await waitFor(() => doc.getElementById('shis'), 10000, 'ledger tab');
    click('#shis');
    await waitFor(() => doc.getElementById('is_s0'), 8000, 'issue dialog');
    setVal('is_s0', '100');
    setVal('is_a0', '10000000');
    click('[data-ok]');
    await settle(doc, 1800);
    await waitFor(() => /صدور|افزایش سرمایه|سهام اولیه/.test(doc.body.textContent), 12000, 'issue row');
    check('share issuance via UI', true);

    // ---------- shares: dividend ----------
    click($$('#shtb button')[2]);
    await waitFor(() => doc.getElementById('dvn'), 10000, 'dividend tab');
    click('#dvn');
    await waitFor(() => doc.getElementById('dv_a'), 8000, 'dividend dialog');
    setVal('dv_a', '1000000');
    click('[data-ok]');
    await waitFor(() => /تقسیم سود/.test(doc.body.textContent), 12000, 'dividend row');
    check('dividend created via UI', true);

    // ---------- shares: current account ----------
    click($$('#shtb button')[3]);
    await waitFor(() => doc.getElementById('gc'), 10000, 'current account tab');
    await waitFor(() => /شریک آزمون/.test(doc.body.textContent), 10000, 'current account row');
    check('partner current account rendered', true);

    // ---------- integrity through API ----------
    const st = await (await fetch(BASE + '/api/status')).json();
    check('server still healthy', st.v === '1.0.0', JSON.stringify(st));
  } catch (e) {
    errors.push('exception: ' + e.message);
    console.log('EXCEPTION ' + e.message);
  }

  console.log('\nPASSED ' + ok.length + ' — FAILED ' + errors.length);
  if (errors.length) { console.log(errors.join('\n')); }
  win.close();
  process.exit(errors.length ? 1 : 0);
})();
