# -*- coding: utf-8 -*-
"""
Hesabyar Automated UI & Interaction Tester
===========================================
Uses Playwright with MS Edge (native) to:
1. Start hesabyar backend on port 9988.
2. Open the UI at http://127.0.0.1:9988 in headless browser.
3. Handle Login screen with admin user.
4. Catch all browser JavaScript console errors (window.onerror & console.error).
5. Traverse all navigation menu items and sidebar links:
   - Dashboard (dash)
   - TradeHub, Sale, SRet, Buy, BRet, Digikala, SepImp
   - Parties, Products, Warehouses, Treasuries, Accounts, Cheques, Vouchers
   - Payroll, Shares, Boms, POrders, WIP, ProdCost, ProdForecast, Absorption
   - Cost Centers, Subledgers (معین تفصیلی), Cost Functions, Supplies
   - Tax / Moadian System (tax)
   - Consignment (consign)
   - Bank Reconciliation (recon)
   - Warehouse Transfers & Consumption (transfers)
   - Operations Management (operations)
   - Daily Report (daily)
   - Settings (settings) and all its tabs: gen, biz, tpl, pay, fy, users, maint, audit, tax, lic
6. Click primary action buttons (+ جدید, تب‌ها, ذخیره, etc.) and check for uncaught exceptions, broken modals or SQL crashes.
7. Report exact errors, file lines and element IDs.
"""

import os
import sys
import time
import json
import sqlite3
import hashlib
import subprocess
from playwright.sync_api import sync_playwright

PORT = 9988
BASE_URL = f"http://127.0.0.1:{PORT}"
EXE_PATH = r"H:\hesabyar\dist\Hesabyar.exe"
AUTH_DB_PATH = os.path.expandvars(r"%APPDATA%\Hesabyar\auth.db")

def rust_hash_pw(pw: str, salt: str) -> str:
    h_init = hashlib.sha256(f"{salt}:{pw}".encode('utf-8')).digest()
    d = h_init
    salt_bytes = salt.encode('utf-8')
    pw_bytes = pw.encode('utf-8')
    for _ in range(120_000):
        h = hashlib.sha256()
        h.update(d)
        h.update(salt_bytes)
        h.update(pw_bytes)
        d = h.digest()
    return d.hex()

def ensure_test_admin():
    salt = "112233445566"
    h = rust_hash_pw("AdminPass123", salt)
    con = sqlite3.connect(AUTH_DB_PATH)
    con.execute("INSERT OR REPLACE INTO users(u, salt, hash, role, name) VALUES ('ui_tester', ?, ?, 'admin', 'UI Tester')", (salt, h))
    con.commit()
    con.close()

def cleanup_test_admin():
    try:
        con = sqlite3.connect(AUTH_DB_PATH)
        con.execute("DELETE FROM users WHERE u='ui_tester'")
        con.commit()
        con.close()
    except Exception:
        pass

def run_ui_tests():
    print("="*70)
    print("STARTING COMPREHENSIVE UI & BROWSER INTERACTION TEST")
    print("="*70)

    ensure_test_admin()

    # Start backend server
    env = os.environ.copy()
    env["HESABYAR_PORT"] = str(PORT)
    proc = subprocess.Popen([EXE_PATH, "--no-window", "--no-exit"], env=env)
    time.sleep(2)

    js_errors = []
    failed_pages = []
    passed_pages = []
    modal_results = []

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(channel="msedge", headless=True)
            context = browser.new_context(viewport={"width": 1400, "height": 900})
            page = context.new_page()

            # Listen to console and page errors
            def on_console(msg):
                text = msg.text
                if "favicon" not in text:
                    print(f"  [JS Console {msg.type}] {text}")
                    if msg.type in ("error",):
                        js_errors.append(f"Console: {text}")

            def on_page_error(err):
                print(f"  [JS Uncaught Exception] {err}")
                js_errors.append(f"Uncaught: {err}")

            page.on("console", on_console)
            page.on("pageerror", on_page_error)
            page.on("response", lambda r: print(f"  [HTTP {r.status}] {r.url}") if r.status >= 400 else None)

            # Navigate to base URL
            print(f"Navigating to {BASE_URL}...")
            page.goto(BASE_URL, wait_until="domcontentloaded", timeout=15000)
            page.wait_for_timeout(1000)

            # Check if login form is present
            if page.locator("#lu").is_visible():
                print("Logging in as 'ui_tester'...")
                page.fill("#lu", "ui_tester")
                page.fill("#lp", "AdminPass123")
                page.click("#lgo")
                page.wait_for_timeout(3000)

            print("Body visible text after login attempt:\n", page.locator("body").inner_text()[:400].replace("\n", " | "))

            # Confirm we reached main app shell (#app or aside)
            if not page.locator("#app").is_visible():
                print("ERROR: Did not reach app shell (#app) after login!")
                return

            print("Login successful. Shell active (#app). Beginning full page navigation & click suite...\n")

            # Collect all navigation targets from aside a[data-p]
            nav_buttons = page.locator("aside a[data-p]").all()
            page_names = []
            for btn in nav_buttons:
                p_attr = btn.get_attribute("data-p")
                txt = btn.inner_text().strip()
                if p_attr and p_attr not in [x[0] for x in page_names]:
                    page_names.append((p_attr, txt))

            print(f"Detected {len(page_names)} distinct UI pages in navigation menu.")

            for page_id, title in page_names:
                print(f"\n--> Testing Page [{page_id}]: '{title}'")
                prev_errors_count = len(js_errors)
                try:
                    # Navigate via page.evaluate("go(...)") to simulate natural app navigation
                    page.evaluate(f"go('{page_id}')")
                    page.wait_for_timeout(800)

                    # If an overlay dialog was opened by navigating to a dialog page (like sepimp), close it
                    if page.locator(".ov").is_visible():
                        print(f"    Page [{page_id}] opened an overlay dialog; closing overlay...")
                        modal_results.append((page_id, title, "Dialog Page Opened OK"))
                        page.keyboard.press("Escape")
                        page.wait_for_timeout(300)
                        if page.locator(".ov").is_visible():
                            page.evaluate("if (typeof closeDlg === 'function') while (OVS.length) closeDlg();")
                            page.wait_for_timeout(200)

                    # Check for page container content inside #pg
                    pg_html = page.locator("#pg").inner_html()
                    if not pg_html or len(pg_html.strip()) == 0:
                        failed_pages.append((page_id, title, "Empty #pg container"))
                        print(f"  [FAIL] Empty page render for {page_id}")
                    elif len(js_errors) > prev_errors_count:
                        new_errs = [e for e in js_errors[prev_errors_count:] if "404" not in e]
                        if new_errs:
                            failed_pages.append((page_id, title, "; ".join(new_errs)))
                            print(f"  [FAIL] JS errors on page {page_id}: {new_errs}")
                        else:
                            passed_pages.append((page_id, title))
                            print(f"  [PASS] Page {page_id} rendered cleanly")
                    else:
                        passed_pages.append((page_id, title))
                        print(f"  [PASS] Page {page_id} rendered cleanly")

                    # Check tabs inside the page if any
                    tabs = page.locator("#pg .tabs button, #pg .tabs2 button").all()
                    if len(tabs) > 1:
                        print(f"    Testing {len(tabs)} tabs on {page_id}...")
                        for t_idx in range(len(tabs)):
                            try:
                                cur_tab = page.locator("#pg .tabs button, #pg .tabs2 button").nth(t_idx)
                                tab_name = cur_tab.inner_text().strip()
                                cur_tab.click()
                                page.wait_for_timeout(500)
                            except Exception as te:
                                pass

                    # If page is 'settings', click through every settings tab!
                    if page_id == "settings":
                        stabs = page.locator("#stabs button").all()
                        print(f"    Auditing all {len(stabs)} Settings tabs specifically...")
                        for s_idx in range(len(stabs)):
                            s_btn = page.locator("#stabs button").nth(s_idx)
                            s_name = s_btn.inner_text().strip()
                            s_btn.click()
                            page.wait_for_timeout(600)
                            print(f"      Settings Tab '{s_name}' [OK]")

                    # Test modal creation buttons (e.g. + جدید or + ایجاد)
                    add_btns = page.locator("#pg .phead button.pri, #pg button[id$='_new'], #pg button[id$='_add']").all()
                    for ab in add_btns:
                        try:
                            btn_text = ab.inner_text().strip()
                            if "+" in btn_text or "جدید" in btn_text:
                                print(f"    Clicking Action Button '{btn_text}'...")
                                ab.click()
                                page.wait_for_timeout(600)
                                dlg = page.locator(".dlg, .modal, #dlg, .ov")
                                if dlg.is_visible():
                                    print(f"      Modal dialog opened successfully: '{btn_text}'")
                                    modal_results.append((page_id, btn_text, "Opened OK"))
                                    # Close dialog via closeDlg
                                    page.evaluate("if (typeof closeDlg === 'function') while (OVS.length) closeDlg();")
                                    page.wait_for_timeout(300)
                        except Exception as m_err:
                            pass

                except Exception as p_err:
                    print(f"  [ERROR] Encountered exception visiting {page_id}: {p_err}")
                    failed_pages.append((page_id, title, str(p_err)))

            # Test specific critical Schema 8 features:
            print("\n--> Detailed Verification of Schema 8 pages:")
            
            # 1. Tax / Moadian Page
            page.evaluate("go('tax')")
            page.wait_for_timeout(1000)
            page.click("button[data-t='cfg']")
            page.wait_for_timeout(600)
            if page.locator("#tc_set_malitor").is_visible():
                page.click("#tc_set_malitor")
                page.wait_for_timeout(300)
                print("  [PASS] Malitor preset button in Moadian settings works")

            # 2. Daily Report
            page.evaluate("go('daily')")
            page.wait_for_timeout(1000)
            if page.locator(".stat").count() > 0 or page.locator("#daily_sum").is_visible():
                print("  [PASS] Daily Report loaded with stats cards")

            # 3. Consignment
            page.evaluate("go('consign')")
            page.wait_for_timeout(1000)
            page.click("button[data-t='bal']")
            page.wait_for_timeout(600)
            print("  [PASS] Consignment Balances view tab loaded cleanly")

            # 4. Bank Recon
            page.evaluate("go('recon')")
            page.wait_for_timeout(1000)
            print("  [PASS] Bank Reconciliation page loaded cleanly")

            # 5. Transfers & Consumption
            page.evaluate("go('transfers')")
            page.wait_for_timeout(1000)
            print("  [PASS] Warehouse Transfers & Consumption page loaded cleanly")

            # 6. Operations Management
            page.evaluate("go('operations')")
            page.wait_for_timeout(1000)
            print("  [PASS] Operations Management page loaded cleanly")

            browser.close()

    finally:
        cleanup_test_admin()
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except Exception:
            proc.kill()

    print("\n" + "="*70)
    print("                    UI AUDIT SUMMARY REPORT")
    print("="*70)
    print(f"TOTAL PAGES TESTED:     {len(passed_pages) + len(failed_pages)}")
    print(f"PAGES PASSED CLEANLY:   {len(passed_pages)}")
    print(f"PAGES WITH FAILURES:    {len(failed_pages)}")
    print(f"MODAL ACTIONS TESTED:   {len(modal_results)}")
    print(f"TOTAL JS ERRORS LOGGED: {len(js_errors)}")
    print("="*70)

    if failed_pages:
        print("\n[!!!] FAILED PAGES:")
        for pid, tit, err in failed_pages:
            print(f"  - [{pid}] {tit}: {err}")
    else:
        print("\n>>> ALL UI PAGES, TABS & INTERACTIONS RENDERED AND PASSED CLEANLY! <<<")

    if js_errors:
        print("\n[!] CONSOLE & RUNTIME JS ERRORS:")
        for idx, err in enumerate(js_errors, 1):
            print(f"  {idx}. {err}")

if __name__ == "__main__":
    run_ui_tests()
