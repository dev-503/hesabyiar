"""آزمون ورود کالا از اکسل: ساخت فایل، فرستادن به /api/xlsx و درج با /api/tx.
اجرا: python tools/xlsxtest.py   (سرور خالی روی BASE با setup انجام‌نشده)
"""
import io
import json
import os
import sys
import urllib.error
import urllib.request

import openpyxl

BASE = os.environ.get("HESABYAR_TEST_BASE", "http://127.0.0.1:47844")
TOK = ""


def call(path, body=None, token=None, raw=None):
    data = raw if raw is not None else (None if body is None else json.dumps(body).encode("utf-8"))
    req = urllib.request.Request(BASE + path, data=data, method="POST" if (body is not None or raw is not None) else "GET")
    req.add_header("content-type", "application/octet-stream" if raw is not None else "application/json")
    if token:
        req.add_header("authorization", "Bearer " + token)
    try:
        with urllib.request.urlopen(req) as r:
            return r.status, json.loads(r.read().decode("utf-8") or "{}")
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read().decode("utf-8") or "{}")


def main():
    global TOK
    st, _ = call("/api/status")
    st, j = call("/api/setup", {"u": "admin", "p": "secret123", "name": "مدیر"})
    if st != 200:
        sys.exit("setup failed: %s" % j)
    TOK = j["t"]
    st, j2 = call("/api/tx", {"ops": [
        {"op": "insert", "table": "fiscal_years", "row": {"title": "1404", "start_date": "1404/01/01", "end_date": "1404/12/30"}}]}, TOK)
    assert st == 200, j2

    wb = openpyxl.Workbook()
    ws = wb.active
    ws.append(["کد", "نام", "واحد", "گروه", "بارکد", "قیمت خرید", "قیمت فروش"])
    ws.append(["", "کالای الف", "عدد", "دسته ۱", "12345", 100000, 150000])
    ws.append(["P2", "کالای ب", "بسته", "دسته ۲", "", 200000, 250000])
    buf = io.BytesIO()
    wb.save(buf)
    data = buf.getvalue()

    st, j = call("/api/xlsx", token=TOK, raw=data)
    print("xlsx status", st, "head", j.get("head"), "rows", len(j.get("rows") or []), "err", j.get("e"))
    if st != 200:
        print("RAW:", j)
    ok = st == 200 and j["head"][0] == "کد" and len(j["rows"]) == 2
    print(("PASS " if ok else "FAIL ") + "parse xlsx")

    # درج همان‌طور که رابط کاربری انجام می‌دهد
    ops = []
    for row in j["rows"]:
        code = row[0].strip() or "10001"
        ops.append({"op": "insert", "table": "products", "row": {
            "code": code, "name": row[1], "unit": row[2], "category": row[3],
            "barcode": row[4] or None, "buy_price": int(float(row[5])), "sell_price": int(float(row[6]))}})
    st, j3 = call("/api/tx", {"ops": ops, "scope": "stock"}, TOK)
    print(("PASS " if st == 200 else "FAIL ") + "insert products", j3)
    st, j4 = call("/api/query", {"sql": "SELECT COUNT(*) c FROM products", "params": []}, TOK)
    print(("PASS " if j4["rows"][0]["c"] == 2 else "FAIL ") + "products count = 2")

    # فایل نامعتبر
    st, j5 = call("/api/xlsx", token=TOK, raw=b"not an excel file")
    print(("PASS " if st == 400 else "FAIL ") + "invalid file rejected", j5)
    return 0 if ok and j3 and j4["rows"][0]["c"] == 2 else 1


if __name__ == "__main__":
    sys.exit(main())
