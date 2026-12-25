import os, sqlite3, sys
ROOT=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def read(p): return open(os.path.join(ROOT,'src',p),encoding='utf-8').read()
db=sqlite3.connect(':memory:')
for f in ('schema.sql','schema2.sql','schema3.sql','schema4.sql','schema5.sql'):
    db.executescript(read(f))
db.execute('PRAGMA user_version=5'); db.commit()
db.executescript(read('schema6.sql')); db.execute('PRAGMA user_version=6'); db.commit()
fails=[]
def ck(n,c,x=''):
    print(('PASS ' if c else 'FAIL ')+n,x); (fails.append(n) if not c else None)
ck('user_version 6',db.execute('PRAGMA user_version').fetchone()[0]==6)
for t in ('doc_meta','inst_contracts','inst_items','inst_guarantors','inst_installments','inst_payments','inst_allocations','inst_cheques','inst_reminders'):
    ck('table '+t,db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",(t,)).fetchone() is not None)
for ix in ('ix_ins_due_open','ix_ins_inst_con','ix_ins_con_due','ix_ins_status_due','ix_ins_pay_party','ix_ins_chq_status'):
    ck('index '+ix,db.execute("SELECT 1 FROM sqlite_master WHERE type='index' AND name=?",(ix,)).fetchone() is not None)
ck('settings seeds',db.execute("SELECT COUNT(*) FROM settings WHERE key LIKE 'ins_%' OR key='invoice_template'").fetchone()[0]>=11)
ck('no fk violations',db.execute('PRAGMA foreign_key_check').fetchall()==[])
print('\n%d failure(s)'%len(fails)); sys.exit(1 if fails else 0)
