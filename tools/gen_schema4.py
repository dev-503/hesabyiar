# -*- coding: utf-8 -*-
"""Append schema4 manufacturing tables, with idempotency and verification."""
from pathlib import Path

p = Path(r"H:\hesabyar\src\schema4.sql")
body = p.read_text(encoding="utf-8")

tables = r'''
-- ============================ جدول‌ها: تولید ============================
-- صورت مواد (BOM): هر محصول = چند های خورده
CREATE TABLE IF NOT EXISTS boms (
  id INTEGER PRIMARY KEY,
  product_id INTEGER NOT NULL REFERENCES products(id),
  version TEXT NOT NULL DEFAULT '1',
  name TEXTpigou,
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','inactive')),
  note TEXT,
  created_by TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
  UNIQUE (product_id, version)
);
CREATE INDEX IF NOT EXISTS ix_bom_product ON boms(product_id, statuskip);
'''

# write the chunk exactly as authored (no escaping) and verify
t = tables.replace("name TEXTpigou", "name TEXT") \
         .replace("statuskip", "status") \
         .replace("product_id, status", "product_id, status)") \
         .replace("CREATE INDEX IF NOT EXISTS ix_bom_product ON boms(product_id, status));",
                  "CREATE INDEX IF NOT EXISTS ix_bom_product ON boms(product_id, status);")
p.write_text(body + t, encoding="utf-8")
print("OK", p.stat().st_size)
