"""API-level integration test for payroll + partners/shares (mirrors the UI payloads)."""
import json
import sys
import time
import urllib.error
import urllib.request

import os
BASE = os.environ.get("HESABYAR_TEST_BASE", "http://127.0.0.1:47837")
TOK = ""
FAILS = []


def call(path, body=None, token=None):
    data = None if body is None else json.dumps(body).encode("utf-8")
    req = urllib.request.Request(BASE + path, data=data,
                                 method="POST" if body is not None else "GET")
    req.add_header("content-type", "application/json")
    if token:
        req.add_header("authorization", "Bearer " + token)
    try:
        with urllib.request.urlopen(req) as r:
            st, raw = r.status, r.read()
    except urllib.error.HTTPError as e:
        st, raw = e.code, e.read()
    try:
        j = json.loads(raw.decode("utf-8")) if raw else {}
    except Exception:
        j = {"_raw": raw[:200]}
    return st, j


def tx(ops):
    st, j = call("/api/tx", {"ops": ops, "scope": ""}, TOK)
    if st != 200:
        raise AssertionError("tx failed: %s" % j)
    return j["ids"]


def q(sql, params=None):
    st, j = call("/api/query", {"sql": sql, "params": params or []}, TOK)
    if st != 200:
        raise AssertionError("query failed: %s\n%s" % (j, sql))
    return j["rows"]


def qv(sql, params=None):
    r = q(sql, params)
    return list(r[0].values())[0] if r else None


def check(name, cond, extra=""):
    print(("PASS " if cond else "FAIL ") + name + (" " + str(extra) if extra else ""))
    if not cond:
        FAILS.append(name)


# ------------------------------------------------------------------ setup
for _ in range(100):
    try:
        st, _ = call("/api/status")
        if st == 200:
            break
    except Exception:
        pass
    time.sleep(0.2)
else:
    sys.exit("server did not start")

st, j = call("/api/status")
check("status/setup", st == 200 and j.get("setup") is True, j)
st, j = call("/api/setup", {"u": "admin", "p": "secret123", "name": "ظ…ط¯غŒط±"})
check("setup admin", st == 200 and "t" in j, j)
TOK = j["t"]

st, j = call("/api/query", {"sql": "SELECT * FROM pragma_user_version", "params": []}, TOK)
check("migration user_version=2", j["rows"][0]["user_version"] == 2, j["rows"])

codes = ["3105", "3106", "3109", "3110", "3111", "5101", "5103", "5104", "8101", "8111"]
acc = {r["code"]: r["id"] for r in q(
    "SELECT id,code FROM accounts WHERE code IN (%s)" % ",".join("?" * len(codes)), codes)}
check("new accounts present", set(codes) <= set(acc), sorted(acc))

# fiscal year + company
tx([{"op": "insert", "table": "fiscal_years", "row": {"title": "1404", "start_date": "1404/01/01", "end_date": "1404/12/30"}},
    {"op": "replace", "table": "settings", "row": {"key": "company_name", "value": "ط´ط±ع©طھ ط¢ط²ظ…ظˆظ†"}}])

# ------------------------------------------------------------------ payroll
tx([{"op": "insert", "table": "employees", "row": {
    "code": "1", "name": "ط¹ظ„غŒ ط±ط¶ط§غŒغŒ", "position": "ط­ط³ط§ط¨ط¯ط§ط±",
    "base_salary": 12000000, "housing": 900000, "food": 1100000, "child": 0, "insured": 1}},
    {"op": "insert", "table": "employees", "row": {
        "code": "2", "name": "ط³ط§ط±ط§ ظ…ط­ظ…ط¯غŒ", "position": "ظپط±ظˆط´ظ†ط¯ظ‡",
        "base_salary": 9000000, "housing": 900000, "food": 1100000, "child": 300000, "insured": 1}}])

emps = {r["code"]: r for r in q("SELECT * FROM employees")}
yid = qv("SELECT id FROM fiscal_years WHERE title='1404'")
yr = 1404


def pay_calc(e, days, ot, bonus, other, tax_manual, ml=30):
    k = max(0, min(ml, days)) / ml
    base = round(e["base_salary"] * k)
    allow = round((e["housing"] + e["food"] + e["child"]) * k)
    gross = base + allow + round(ot) + round(bonus)
    rate_emp, rate_er, cap = 7, 23, 0
    ins_base = min(gross, cap) if cap > 0 else gross
    ins_emp = round(ins_base * rate_emp / 100)
    ins_er = round(ins_base * rate_er / 100)
    taxable = gross - ins_emp - 0
    tax = round(taxable * 0 / 100) if tax_manual is None else round(tax_manual)
    otherd = round(other)
    return dict(base=base, allowances=allow, overtime=round(ot), bonus=round(bonus), gross=gross,
                ins_emp=ins_emp, ins_er=ins_er, tax=tax, other_ded=otherd,
                net=gross - ins_emp - tax - otherd)


slips = []
for code, days, ot, bonus, other, taxm in (("1", 30, 0, 0, 0, None), ("2", 25, 2000000, 1000000, 500000, None)):
    s = pay_calc(emps[code], days, ot, bonus, other, taxm)
    s["employee_id"] = emps[code]["id"]
    s["days"] = days
    slips.append(s)

T = dict(gross=0, er=0, net=0, tax=0, ins=0, other=0)
for s in slips:
    T["gross"] += s["gross"]; T["er"] += s["ins_er"]; T["net"] += s["net"]
    T["tax"] += s["tax"]; T["ins"] += s["ins_emp"] + s["ins_er"]; T["other"] += s["other_ded"]
T["net"] += (T["gross"] + T["er"]) - (T["net"] + T["tax"] + T["ins"] + T["other"])

desc = "ط­ظ‚ظˆظ‚ ظˆ ط¯ط³طھظ…ط²ط¯ طھغŒط± 1404"
ops = [{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": "1404/04/31", "kind": "payroll", "description": desc, "created_by": "admin"}},
       {"op": "insert", "table": "payroll_runs", "row": {"year_id": yid, "month": 4, "date": "1404/04/31", "voucher_id": "@0", "created_by": "admin"}}]
vl = [(acc["8101"], T["gross"], 0)]
if T["er"]:
    vl.append((acc["8111"], T["er"], 0))
if T["net"]:
    vl.append((acc["3105"], 0, T["net"]))
if T["tax"]:
    vl.append((acc["3106"], 0, T["tax"]))
if T["ins"]:
    vl.append((acc["3109"], 0, T["ins"]))
if T["other"]:
    vl.append((acc["3110"], 0, T["other"]))
for i, (ac, d, c) in enumerate(vl):
    ops.append({"op": "insert", "table": "voucher_lines",
                "row": {"voucher_id": "@0", "row_no": i + 1, "account_id": ac, "debit": d, "credit": c}})
ops.append({"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}})
for s in slips:
    ops.append({"op": "insert", "table": "payroll_slips",
                "row": {"run_id": "@1", "employee_id": s["employee_id"], "days": s["days"],
                        "base": s["base"], "allowances": s["allowances"], "overtime": s["overtime"],
                        "bonus": s["bonus"], "gross": s["gross"], "ins_emp": s["ins_emp"],
                        "ins_er": s["ins_er"], "tax": s["tax"], "other_ded": s["other_ded"], "net": s["net"]}})
ids = tx(ops)
run_id = ids[1]
check("payroll run created", qv("SELECT COUNT(*) FROM payroll_slips WHERE run_id=?", [run_id]) == 2)
check("payroll voucher posted+balanced",
      qv("SELECT COUNT(*) FROM vouchers WHERE id=(SELECT voucher_id FROM payroll_runs WHERE id=?) AND status='posted'", [run_id]) == 1)
check("payroll net stored", qv("SELECT COALESCE(SUM(net),0) FROM payroll_slips WHERE run_id=?", [run_id]) == T["net"], T["net"])

# payment
net = T["net"]
tid = qv("SELECT id FROM treasuries ORDER BY id LIMIT 1")
gl = qv("SELECT gl_account_id FROM treasuries WHERE id=?", [tid])
pd = "1404/04/31"
pops = [{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": pd, "kind": "payroll_pay", "src_id": run_id, "description": "ظ¾ط±ط¯ط§ط®طھ ط­ظ‚ظˆظ‚", "created_by": "admin"}},
        {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 1, "account_id": acc["3105"], "debit": net, "credit": 0}},
        {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 2, "account_id": gl, "debit": 0, "credit": net, "bank_id": tid}},
        {"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}},
        {"op": "update", "table": "payroll_runs", "id": run_id, "row": {"paid_date": pd, "pay_voucher_id": "@0"}},
        {"op": "update", "table": "payroll_slips", "where": {"run_id": run_id}, "row": {"paid_date": pd, "pay_voucher_id": "@0"}}]
tx(pops)
check("payroll paid", qv("SELECT COUNT(*) FROM payroll_slips WHERE run_id=? AND paid_date IS NOT NULL", [run_id]) == 2)
check("payroll payable cleared",
      qv("SELECT COALESCE(SUM(debit-credit),0) FROM voucher_lines WHERE account_id=?", [acc["3105"]]) == 0)

# undo payment
v = qv("SELECT id FROM vouchers WHERE kind='payroll_pay' AND src_id=? ORDER BY id DESC LIMIT 1", [run_id])
tx([{"op": "update", "table": "vouchers", "id": v, "row": {"status": "draft"}},
    {"op": "delete", "table": "voucher_lines", "where": {"voucher_id": v}},
    {"op": "update", "table": "payroll_runs", "id": run_id, "row": {"paid_date": None, "pay_voucher_id": None}},
    {"op": "update", "table": "payroll_slips", "where": {"run_id": run_id}, "row": {"paid_date": None, "pay_voucher_id": None}},
    {"op": "delete", "table": "vouchers", "id": v}])
check("payroll payment undone", qv("SELECT COUNT(*) FROM payroll_slips WHERE run_id=? AND paid_date IS NOT NULL", [run_id]) == 0)

# ------------------------------------------------------------------ shares
tx([{"op": "insert", "table": "parties", "row": {"code": "100001", "name": "ط´ط±غŒع© ط§ظ„ظپ", "type": "both"}},
    {"op": "insert", "table": "shareholders", "row": {"party_id": "@0", "name": "ط´ط±غŒع© ط§ظ„ظپ"}}])
tx([{"op": "insert", "table": "parties", "row": {"code": "100002", "name": "ط´ط±غŒع© ط¨", "type": "both"}},
    {"op": "insert", "table": "shareholders", "row": {"party_id": "@0", "name": "ط´ط±غŒع© ط¨"}}])
sh = {r["name"]: r for r in q("SELECT * FROM shareholders")}

shares = 1000
price = 100000
total_cap = shares * price
cop = [{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": "1404/02/01", "kind": "capital", "description": "ط§ظپط²ط§غŒط´ ط³ط±ظ…ط§غŒظ‡", "created_by": "admin"}},
       {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 1, "account_id": acc["5103"], "debit": total_cap, "credit": 0}},
       {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 2, "account_id": acc["5101"], "debit": 0, "credit": total_cap}},
       {"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}}]
cop.append({"op": "insert", "table": "share_txns", "row": {"date": "1404/02/01", "shareholder_id": sh["ط´ط±غŒع© ط§ظ„ظپ"]["id"], "kind": "issue", "shares": 800, "amount": 80000000, "voucher_id": "@0"}})
cop.append({"op": "insert", "table": "share_txns", "row": {"date": "1404/02/01", "shareholder_id": sh["ط´ط±غŒع© ط¨"]["id"], "kind": "issue", "shares": 200, "amount": 20000000, "voucher_id": "@0"}})
tx(cop)
check("capital account credited", qv("SELECT COALESCE(SUM(credit-debit),0) FROM voucher_lines WHERE account_id=?", [acc["5101"]]) == total_cap)

# transfer 100 shares A -> B
tx([{"op": "insert", "table": "share_txns", "row": {"date": "1404/03/01", "shareholder_id": sh["ط´ط±غŒع© ط§ظ„ظپ"]["id"], "kind": "transfer_out", "shares": -100, "amount": 0, "note": "ط§ظ†طھظ‚ط§ظ„"}},
    {"op": "insert", "table": "share_txns", "row": {"date": "1404/03/01", "shareholder_id": sh["ط´ط±غŒع© ط¨"]["id"], "kind": "transfer_in", "shares": 100, "amount": 0, "link_id": "@0", "note": "ط§ظ†طھظ‚ط§ظ„"}}])
check("transfer kept total", qv("SELECT COALESCE(SUM(shares),0) FROM share_txns") == shares)
check("transfer linked", qv("SELECT COUNT(*) FROM share_txns WHERE kind='transfer_in' AND link_id IS NOT NULL") == 1)

# dividend 50,000,000 => 700/300 split
amt = 50000000
holders = q("SELECT s.id,s.party_id,s.name,COALESCE((SELECT SUM(t.shares) FROM share_txns t WHERE t.shareholder_id=s.id AND t.date<='1404/05/01'),0) sh FROM shareholders s WHERE s.active=1")
holders = [h for h in holders if h["sh"] > 0]
s = sum(h["sh"] for h in holders)
left = amt
drows = []
for i, h in enumerate(holders):
    a = left if i == len(holders) - 1 else round(amt * h["sh"] / s)
    left -= a
    drows.append((h, a))

dops = [{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": "1404/05/01", "kind": "dividend", "description": "طھظ‚ط³غŒظ… ط³ظˆط¯", "created_by": "admin"}},
        {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 1, "account_id": acc["5103"], "debit": amt, "credit": 0}}]
for i, (h, a) in enumerate(drows):
    dops.append({"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 2 + i, "account_id": acc["3111"], "debit": 0, "credit": a, "party_id": h["party_id"]}})
dops.append({"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}})
dops.append({"op": "insert", "table": "dividend_runs", "row": {"year_id": yid, "date": "1404/05/01", "amount": amt, "account_id": acc["5103"], "voucher_id": "@0", "created_by": "admin"}})
runref = len(dops) - 1
for h, a in drows:
    dops.append({"op": "insert", "table": "dividend_slips", "row": {"run_id": "@%d" % runref, "shareholder_id": h["id"], "shares": h["sh"], "amount": a}})
did = tx(dops)[runref]
check("dividend split proportional",
      qv("SELECT COALESCE(SUM(amount),0) FROM dividend_slips WHERE run_id=?", [did]) == amt)
check("dividend payable 3111", qv("SELECT COALESCE(SUM(credit-debit),0) FROM voucher_lines WHERE account_id=?", [acc["3111"]]) == amt)

# pay dividend
sl = q("SELECT s.amount, sh.party_id FROM dividend_slips s JOIN shareholders sh ON sh.id=s.shareholder_id WHERE s.run_id=? AND s.amount>0", [did])
pops2 = [{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": "1404/05/02", "kind": "dividend_pay", "src_id": did, "description": "ظ¾ط±ط¯ط§ط®طھ ط³ظˆط¯", "created_by": "admin"}}]
for i, x in enumerate(sl):
    pops2.append({"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": i + 1, "account_id": acc["3111"], "debit": x["amount"], "credit": 0, "party_id": x["party_id"]}})
pops2.append({"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 99, "account_id": gl, "debit": 0, "credit": amt, "bank_id": tid}})
pops2.append({"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}})
pops2.append({"op": "update", "table": "dividend_runs", "id": did, "row": {"paid_date": "1404/05/02", "pay_voucher_id": "@0"}})
tx(pops2)
check("dividend paid cleared", qv("SELECT COALESCE(SUM(debit-credit),0) FROM voucher_lines WHERE account_id=?", [acc["3111"]]) == 0)

# partner current account: withdraw 5,000,000
wid = sh["ط´ط±غŒع© ط§ظ„ظپ"]["id"]
party = sh["ط´ط±غŒع© ط§ظ„ظپ"]["party_id"]
tx([{"op": "insert", "table": "vouchers", "row": {"year_id": yid, "date": "1404/06/01", "kind": "partner", "description": "ط¨ط±ط¯ط§ط´طھ ط´ط±غŒع© â€” ط´ط±غŒع© ط§ظ„ظپ", "created_by": "admin"}},
    {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 1, "account_id": acc["5104"], "debit": 5000000, "credit": 0, "party_id": party}},
    {"op": "insert", "table": "voucher_lines", "row": {"voucher_id": "@0", "row_no": 2, "account_id": gl, "debit": 0, "credit": 5000000, "bank_id": tid}},
    {"op": "update", "table": "vouchers", "id": "@0", "row": {"status": "posted"}}])
check("partner current account debit",
      qv("SELECT COALESCE(SUM(debit-credit),0) FROM bal_summary WHERE account_id=? AND party_id=?", [acc["5104"], party]) == 5000000)

# ------------------------------------------------------------------ integrity
st, j = call("/api/maint", {"action": "check"}, TOK)
check("integrity ok", st == 200 and j["integrity"] == "ok" and j["fk"] == 0 and j["unbalanced"] == 0
      and j["bal_diff"] == 0 and j["stock_diff"] == 0, j)

print("\n%d failure(s)" % len(FAILS))
sys.exit(1 if FAILS else 0)

