import openpyxl

path = r"C:\Users\Iran\Downloads\اکسل-کدینگ-حسابداری-تولیدی-سپیدار1.xlsx"
out = open(r"H:\hesabyar\tools\sepidar_coding.txt", "w", encoding="utf-8")
wb = openpyxl.load_workbook(path, data_only=True)
for ws in wb.worksheets:
    out.write("=== SHEET: %s dims: %s ===\n" % (ws.title, ws.dimensions))
    for row in ws.iter_rows(values_only=True):
        if all(c is None for c in row):
            continue
        cells = [("" if c is None else str(c).strip()) for c in row]
        while cells and cells[-1] == "":
            cells.pop()
        if not cells:
            continue
        out.write(" | ".join(cells) + "\n")
    out.write("\n")
out.close()

