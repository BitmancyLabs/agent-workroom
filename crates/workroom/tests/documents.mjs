// Word documents and Excel workbooks for the page tests, made of the few parts Workroom reads.
import zlib from "node:zlib";

// A zip of the given files, deflated, as Word and Excel write them (CRC-32 by hand: older Node has no zlib.crc32).
const CRC = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = CRC[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
function zipOf(files) {
  const parts = [], central = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const raw = Buffer.from(text), packed = zlib.deflateRawSync(raw), n = Buffer.from(name);
    const head = Buffer.alloc(30); head.writeUInt32LE(0x04034b50, 0); head.writeUInt16LE(20, 4); head.writeUInt16LE(8, 8);
    head.writeUInt32LE(crc32(raw), 14); head.writeUInt32LE(packed.length, 18); head.writeUInt32LE(raw.length, 22); head.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46); c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(8, 10);
    c.writeUInt32LE(crc32(raw), 16); c.writeUInt32LE(packed.length, 20); c.writeUInt32LE(raw.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(at, 42);
    parts.push(head, n, packed); central.push(c, n); at += 30 + n.length + packed.length;
  }
  const cd = Buffer.concat(central), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(central.length / 2, 8); end.writeUInt16LE(central.length / 2, 10); end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, cd, end]);
}
const esc = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
// A paragraph is its text, { h: 1, text } for a heading, or { row: [...] } for a table's row.
const run = (t) => `<w:r><w:t xml:space="preserve">${esc(t)}</w:t></w:r>`;
const block = (p) => (typeof p === "string" ? `<w:p>${run(p)}</w:p>`
  : p.row ? `<w:tr>${p.row.map((c) => `<w:tc><w:p>${run(c)}</w:p></w:tc>`).join("")}</w:tr>` : `<w:p><w:pPr><w:outlineLvl w:val="${p.h - 1}"/></w:pPr>${run(p.text)}</w:p>`);
export const docx = (paragraphs) => zipOf({ "[Content_Types].xml": "<Types/>", "word/document.xml":
  `<?xml version="1.0"?><w:document xmlns:w="w"><w:body>${paragraphs.map(block).join("").replace(/(<w:tr>.*<\/w:tr>)/, "<w:tbl>$1</w:tbl>")}</w:body></w:document>` });
// A cell is a number, a text, or { day: 46392 } for a number shown as a day. `more`: further sheets, by their names.
const cellOf = (v, at) => (v.day ? `<c r="${at}" s="1"><v>${v.day}</v></c>` : typeof v === "number" ? `<c r="${at}"><v>${v}</v></c>` : `<c r="${at}" t="inlineStr"><is><t>${esc(v)}</t></is></c>`);
const sheetOf = (rows) => `<worksheet><sheetData>${rows.map((r, i) => `<row r="${i + 1}">${r.map((v, j) => cellOf(v, `${String.fromCharCode(65 + j)}${i + 1}`)).join("")}</row>`).join("")}</sheetData></worksheet>`;
export const xlsx = (rows, more = {}) => {
  const sheets = Object.entries({ Budget: rows, ...more });
  return zipOf({ "xl/workbook.xml": `<workbook><sheets>${sheets.map(([name], i) => `<sheet name="${name}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`).join("")}</sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": `<Relationships>${sheets.map((_, i) => `<Relationship Id="rId${i + 1}" Target="worksheets/sheet${i + 1}.xml"/>`).join("")}</Relationships>`,
    "xl/styles.xml": `<styleSheet><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>`,
    ...Object.fromEntries(sheets.map(([, its], i) => [`xl/worksheets/sheet${i + 1}.xml`, sheetOf(its)])) });
};
