-- Schema 9: High-volume accounting performance indexes (5k–100k+ vouchers)
CREATE INDEX IF NOT EXISTS ix_vl_sub ON voucher_lines(sub_id) WHERE sub_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_ti_doc ON tax_invoices(doc_id);
CREATE INDEX IF NOT EXISTS ix_docs_kind_year_date ON documents(kind, year_id, date DESC, no DESC);
CREATE INDEX IF NOT EXISTS ix_vouchers_status ON vouchers(status, year_id);
CREATE INDEX IF NOT EXISTS ix_vl_sub_year ON voucher_lines(sub_id, year_id, date) WHERE sub_id IS NOT NULL;
