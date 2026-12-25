"""آزمون مهاجرت: یک پایگاه‌داده‌ی نسخه ۱ می‌سازد، برنامه‌ی جدید را اجرا می‌کند و
بدون‌ازدست‌رفتن داده‌ها به نسخه ۲ ارتقا را بررسی می‌کند.
اجرا: python tools/migrationtest.py
"""
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import time
import urllib.request

EXE = os.environ.get("HESABYAR_EXE", r"H:\hesabyar\target\release\hesabyar.exe")
ROOT = os.environ.get("HESABYAR_MIG_ROOT", r"H:\hesabyar\_upg")
PORT = os.environ.get("HESABYAR_PORT", "47845")
BASE = "http://127.0.0.1:" + PORT


def wait_server(t=25):
    t0 = time.time()
    while time.time() - t0 < t:
        try:
            with urllib.request.urlopen(BASE + "/api/status", timeout=2) as r:
                if r.status == 200:
                    return True
        except Exception:
            pass
        time.sleep(0.25)
    return False


def main():
    shutil.rmtree(ROOT, ignore_errors=True)
    data = os.path.join(ROOT, "Hesabyar")
    os.makedirs(data, exist_ok=True)
    schema = open(os.path.join(os.path.dirname(__file__), "..", "src", "schema.sql"), encoding="utf-8").read()
    c = sqlite3.connect(os.path.join(data, "hesab.db"))
    c.executescript(schema)
    c.execute("INSERT INTO fiscal_years(title,start_date,end_date) VALUES('1403','1403/01/01','1403/12/30')")
    c.execute("INSERT INTO parties(code,name,type) VALUES('100001','مشتری قدیمی','customer')")
    c.execute("PRAGMA user_version=1")
    c.commit()
    v1_tables = c.execute("SELECT COUNT(*) FROM sqlite_master WHERE type='table'").fetchone()[0]
    c.close()
    print("v1 db created: tables=%d" % v1_tables)

    env = dict(os.environ, APPDATA=ROOT, HESABYAR_PORT=PORT, HESABYAR_NO_UPDATE="1")
    p = subprocess.Popen([EXE, "--no-window"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fails = []
    try:
        if not wait_server():
            raise SystemExit("server did not start")
        tok = post("/api/setup", {"u": "admin", "p": "secret123", "name": "m"})["t"]

        def check(name, cond, extra=""):
            print(("PASS " if cond else "FAIL ") + name, extra)
            if not cond:
                fails.append(name)

        ver = q("SELECT * FROM pragma_user_version", tok)[0]["user_version"]
        check("user_version = 2", ver == 2, ver)
        nt = q("SELECT COUNT(*) c FROM sqlite_master WHERE type='table' AND name IN "
               "('employees','payroll_runs','payroll_slips','shareholders','share_txns','dividend_runs','dividend_slips')", tok)[0]["c"]
        check("all v2 tables created", nt == 7, nt)
        yr = q("SELECT title FROM fiscal_years WHERE title='1403'", tok)
        check("old data preserved", len(yr) == 1, yr)
        pt = q("SELECT name FROM parties WHERE code='100001'", tok)
        check("old party preserved", pt and pt[0]["name"] == "مشتری قدیمی", pt)
        na = q("SELECT COUNT(*) c FROM accounts WHERE code IN ('3109','3110','3111','8111')", tok)[0]["c"]
        check("new accounts added", na == 4, na)
        fk = q("SELECT COUNT(*) c FROM pragma_foreign_key_check", tok)[0]["c"]
        check("no fk violations", fk == 0, fk)
        post("/api/shutdown", {}, tok)
    finally:
        time.sleep(1)
        try:
            p.terminate()
        except Exception:
            pass
    print("\n%d failure(s)" % len(fails))
    return 1 if fails else 0


def post(path, body, tok=None):
    req = urllib.request.Request(BASE + path, data=json.dumps(body).encode("utf-8"), method="POST")
    req.add_header("content-type", "application/json")
    if tok:
        req.add_header("authorization", "Bearer " + tok)
    with urllib.request.urlopen(req, timeout=10) as r:
        return json.loads(r.read().decode("utf-8") or "{}")


def q(sql, tok):
    return post("/api/query", {"sql": sql, "params": []}, tok)["rows"]


if __name__ == "__main__":
    sys.exit(main())
