from pathlib import Path
from zipfile import ZipFile, ZIP_STORED
base=Path('.local-tools')
base.mkdir(exist_ok=True)
if any((base/f"million.{ext}").exists() for ext in ("csv","xlsx")):
    raise SystemExit("Fixture files already exist. Use the existing fixtures or move them first.")
with (base/'million.csv').open('x',encoding='utf-8',newline='') as f:
 f.write("識別子,値,分類,補足\n")
 for i in range(1,1000001):
    f.write(f"{i:08},0.1,{i%10},"+"テスト用データ"*4+"\n")
with ZipFile(base/'million.xlsx','x',compression=ZIP_STORED) as z:
 z.writestr('[Content_Types].xml','<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>')
 prefix='http://schemas.openxmlformats.org/officeDocument/2006/relationships'
 ns='http://schemas.openxmlformats.org/spreadsheetml/2006/main'
 def rel(ty,target):
  return f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{prefix}/{ty}" Target="{target}"/></Relationships>'
 z.writestr('_rels/.rels',rel('officeDocument','xl/workbook.xml'))
 z.writestr('xl/workbook.xml',f'<workbook xmlns="{ns}" xmlns:r="{prefix}"><sheets><sheet name="表1" sheetId="1" r:id="rId1"/></sheets></workbook>')
 z.writestr('xl/_rels/workbook.xml.rels',rel('worksheet','worksheets/sheet1.xml'))
 with z.open('xl/worksheets/sheet1.xml','w') as f:
  f.write(f'<worksheet xmlns="{ns}"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>識別子</t></is></c><c r="B1" t="inlineStr"><is><t>値</t></is></c><c r="C1" t="inlineStr"><is><t>分類</t></is></c></row>'.encode())
  for i in range(1,1000001):
   n=i+1
   f.write(f'<row r="{n}"><c r="A{n}" t="inlineStr"><is><t>{i:08}</t></is></c><c r="B{n}"><v>0.1</v></c><c r="C{n}"><v>{i%10}</v></c></row>'.encode())
  f.write(b'</sheetData></worksheet>')
