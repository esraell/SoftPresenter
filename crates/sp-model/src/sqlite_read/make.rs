//! SQLite files put together byte by byte for tests: SoftPresenter never writes one otherwise.

use super::{MAGIC, Value, on_its_page};

/// How a database made here is laid out.
#[derive(Clone, Copy)]
pub struct Make {
    pub page_size: usize,
    pub kept_back: usize,
    /// 1 for UTF-8, 2 and 3 for UTF-16.
    pub encoding: u32,
}

pub const PLAIN: Make = Make { page_size: 512, kept_back: 0, encoding: 1 };

pub fn write_varint(value: u64) -> Vec<u8> {
    if value >> 56 != 0 {
        let mut bytes: Vec<u8> = (0..8).map(|i| ((value >> (57 - 7 * i)) as u8 & 0x7f) | 0x80).collect();
        bytes.push(value as u8);
        return bytes;
    }
    let mut bytes = vec![(value & 0x7f) as u8];
    let mut rest = value >> 7;
    while rest != 0 {
        bytes.insert(0, (rest & 0x7f) as u8 | 0x80);
        rest >>= 7;
    }
    bytes
}

/// A row's bytes: the list of kinds, then the values.
pub fn record(values: &[Value], make: Make) -> Vec<u8> {
    let (mut kinds, mut body) = (Vec::new(), Vec::new());
    for value in values {
        let (kind, bytes): (u64, Vec<u8>) = match value {
            Value::Null => (0, Vec::new()),
            Value::Integer(0) => (8, Vec::new()),
            Value::Integer(1) => (9, Vec::new()),
            Value::Integer(n) if i8::try_from(*n).is_ok() => (1, vec![*n as u8]),
            Value::Integer(n) if i16::try_from(*n).is_ok() => (2, (*n as i16).to_be_bytes().to_vec()),
            Value::Integer(n) if (-(1 << 23)..(1 << 23)).contains(n) => (3, n.to_be_bytes()[5..].to_vec()),
            Value::Integer(n) if i32::try_from(*n).is_ok() => (4, (*n as i32).to_be_bytes().to_vec()),
            Value::Integer(n) if (-(1_i64 << 47)..(1 << 47)).contains(n) => (5, n.to_be_bytes()[2..].to_vec()),
            Value::Integer(n) => (6, n.to_be_bytes().to_vec()),
            Value::Real(x) => (7, x.to_be_bytes().to_vec()),
            Value::Blob(bytes) => (12 + 2 * bytes.len() as u64, bytes.clone()),
            Value::Text(text) => {
                let bytes: Vec<u8> = match make.encoding {
                    2 => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                    3 => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                    _ => text.as_bytes().to_vec(),
                };
                (13 + 2 * bytes.len() as u64, bytes)
            }
        };
        kinds.extend(write_varint(kind));
        body.extend(bytes);
    }
    // The list's length counts its own bytes.
    let mut length = kinds.len() + 1;
    if write_varint(length as u64).len() > 1 {
        length += 1;
    }
    let mut row = write_varint(length as u64);
    row.extend(kinds);
    row.extend(body);
    row
}

/// One row's cell on a page of rows: the whole row when it fits, else its start and the page
/// the rest is on.
pub fn row_cell(rowid: i64, row: &[u8], make: Make, overflow: u32) -> Vec<u8> {
    let here = on_its_page(row.len() as u64, (make.page_size - make.kept_back) as u64);
    let mut cell = write_varint(row.len() as u64);
    cell.extend(write_varint(rowid as u64));
    cell.extend(&row[..here]);
    if here < row.len() {
        cell.extend(overflow.to_be_bytes());
    }
    cell
}

/// The overflow pages for the rest of a row, the first numbered `first`.
pub fn overflow_pages(row: &[u8], make: Make, first: u32) -> Vec<Vec<u8>> {
    let usable = make.page_size - make.kept_back;
    let here = on_its_page(row.len() as u64, usable as u64);
    let chunks: Vec<&[u8]> = row[here..].chunks(usable - 4).collect();
    chunks
        .iter()
        .enumerate()
        .map(|(at, chunk)| {
            let next = if at + 1 < chunks.len() { first + at as u32 + 1 } else { 0 };
            let mut page = next.to_be_bytes().to_vec();
            page.extend(*chunk);
            page.resize(make.page_size, 0);
            page
        })
        .collect()
}

/// A cell on a page of pages: the page below, and the last row number on it.
pub fn child_cell(child: u32, key: i64) -> Vec<u8> {
    let mut cell = child.to_be_bytes().to_vec();
    cell.extend(write_varint(key as u64));
    cell
}

/// A page of a table: of rows (`right` is `None`) or of pages below (`right` is the last).
pub fn page(make: Make, number: u32, cells: &[Vec<u8>], right: Option<u32>) -> Vec<u8> {
    let mut page = vec![0_u8; make.page_size];
    let header = if number == 1 { 100 } else { 0 };
    page[header] = if right.is_some() { 5 } else { 13 };
    page[header + 3..header + 5].copy_from_slice(&(cells.len() as u16).to_be_bytes());
    let list = header + if right.is_some() { 12 } else { 8 };
    if let Some(right) = right {
        page[header + 8..header + 12].copy_from_slice(&right.to_be_bytes());
    }
    let mut end = make.page_size - make.kept_back;
    for (at, cell) in cells.iter().enumerate() {
        end -= cell.len();
        page[end..end + cell.len()].copy_from_slice(cell);
        page[list + 2 * at..list + 2 * at + 2].copy_from_slice(&(end as u16).to_be_bytes());
    }
    page[header + 5..header + 7].copy_from_slice(&(end as u16).to_be_bytes());
    page
}

/// The first page: the file's header, and the list of tables (name, first page, statement).
pub fn first_page(make: Make, tables: &[(&str, i64, &str)]) -> Vec<u8> {
    let cells: Vec<Vec<u8>> = tables
        .iter()
        .enumerate()
        .map(|(at, (name, root, sql))| {
            let text = |text: &str| Value::Text(text.to_owned());
            let row = record(&[text("table"), text(name), text(name), Value::Integer(*root), text(sql)], make);
            row_cell(at as i64 + 1, &row, make, 0)
        })
        .collect();
    let mut first = page(make, 1, &cells, None);
    first[..16].copy_from_slice(MAGIC);
    let size = if make.page_size == 65536 { 1 } else { make.page_size as u16 };
    first[16..18].copy_from_slice(&size.to_be_bytes());
    first[18..24].copy_from_slice(&[1, 1, make.kept_back as u8, 64, 32, 32]);
    first[56..60].copy_from_slice(&make.encoding.to_be_bytes());
    first
}

/// A table to put in a database: its name, the statement that made it, and its rows by their
/// numbers, in order.
pub struct Table<'a> {
    pub name: &'a str,
    pub sql: &'a str,
    pub rows: Vec<(i64, Vec<Value>)>,
}

/// A database of these tables, however many rows they have: pages of 4096 bytes, each table's
/// rows on as many as they take, with the pages above that point to them.
pub fn database(tables: &[Table]) -> Vec<u8> {
    let make = Make { page_size: 4096, ..PLAIN };
    // The pages after the first, in order: the first here is page 2.
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut roots = Vec::new();
    for table in tables {
        // Each page made so far of this level: its number and the last row on it.
        let mut level: Vec<(u32, i64)> = Vec::new();
        let (mut cells, mut size): (Vec<Vec<u8>>, usize) = (Vec::new(), 0);
        let mut last = 0;
        for (rowid, values) in &table.rows {
            let row = record(values, make);
            let next = pages.len() as u32 + 2;
            let overflow = overflow_pages(&row, make, next);
            let cell = row_cell(*rowid, &row, make, next);
            pages.extend(overflow);
            if size + cell.len() + 2 > make.page_size - 8 {
                let number = pages.len() as u32 + 2;
                pages.push(page(make, number, &std::mem::take(&mut cells), None));
                level.push((number, last));
                size = 0;
            }
            size += cell.len() + 2;
            cells.push(cell);
            last = *rowid;
        }
        let number = pages.len() as u32 + 2;
        pages.push(page(make, number, &cells, None));
        level.push((number, last));
        while level.len() > 1 {
            let mut above = Vec::new();
            for below in level.chunks(200) {
                let Some(((right, end), before)) = below.split_last() else { continue };
                let cells: Vec<Vec<u8>> = before.iter().map(|(child, key)| child_cell(*child, *key)).collect();
                let number = pages.len() as u32 + 2;
                pages.push(page(make, number, &cells, Some(*right)));
                above.push((number, *end));
            }
            level = above;
        }
        roots.push((table.name, i64::from(level[0].0), table.sql));
    }
    let mut file = first_page(make, &roots);
    file.extend(pages.concat());
    file
}
