import os
import re
import sqlite3
import subprocess
import time
import requests

def test_sql_in_ui():
    print("=== [1] Testing SQL statements inside ui/index.html ===")
    db_path = os.path.expandvars(r"%APPDATA%\Hesabyar\hesab.db")
    if not os.path.exists(db_path):
        print(f"ERROR: DB not found at {db_path}")
        return []

    con = sqlite3.connect(db_path)
    with open(r"H:\hesabyar\ui\index.html", encoding="utf-8") as f:
        html = f.read()

    # Find string literals containing SELECT, INSERT, UPDATE, DELETE
    pattern = r'(["\'`])((?:SELECT|INSERT|UPDATE|DELETE)\s+[^"\'`]+)\1'
    matches = re.findall(pattern, html, re.IGNORECASE)
    print(f"Found {len(matches)} potential raw SQL queries in UI.")

    failures = []
    for quote, raw_sql in matches:
        sql = raw_sql.strip()
        # ignore lines with JS string concatenation or dynamic parts for raw explain
        if any(c in sql for c in ['+', '${', '\n']):
            continue
        # replace ? placeholders with 1
        explain_sql = re.sub(r'\?', '1', sql)
        # remove trailing semicolons
        explain_sql = explain_sql.rstrip(';')
        try:
            con.execute(f"EXPLAIN {explain_sql}")
        except Exception as e:
            failures.append((sql, str(e)))

    if failures:
        print(f"FAILED SQL queries: {len(failures)}")
        for s, err in failures:
            print(f"  SQL: {s[:120]}...\n  ERR: {err}\n")
    else:
        print("ALL verifiable raw SQL statements passed SQLite EXPLAIN syntax check! [OK]")
    return failures

if __name__ == "__main__":
    test_sql_in_ui()
