//! Sparse tables (a few filled columns, many empty ones) and separators that
//! also live inside values (the `/` of a date) must not fool the guess.
//! All data here is made up.

use natendo_engine::{Document, OpenOptions};

fn open(text: &str, ext: &str) -> Document {
    Document::from_bytes(text.as_bytes().to_vec(), OpenOptions::default(), Some(ext)).unwrap()
}

fn expect(text: &str, ext: &str, sep: &str, cols: u32) -> Document {
    let d = open(text, ext);
    assert_eq!(
        d.format().dialect.delimiter_str(),
        sep,
        "separator of {text:.60?}"
    );
    assert_eq!(d.col_count(), cols, "columns of {text:.60?}");
    d
}

fn sparse(rows: usize, eol: &str, header: bool) -> String {
    let mut s = String::new();
    if header {
        s += &format!("VoterId,VoteDate{}{eol}", ",".repeat(15));
    }
    for i in 0..rows {
        s += &format!(
            "{},{}/{}/2026{}{eol}",
            100_000 + i * 7,
            1 + i % 12,
            1 + i % 28,
            ",".repeat(15)
        );
    }
    s
}

#[test]
fn sparse_comma_file_with_dates() {
    for rows in [88, 10, 4] {
        for eol in ["\r\n", "\n"] {
            for header in [false, true] {
                let d = expect(&sparse(rows, eol, header), "csv", ",", 17);
                let first = d.row_values(0).unwrap();
                assert_eq!(first.len(), 17);
                // The date is whole, in the second column.
                let cell = &d.row_values(if header { 1 } else { 0 }).unwrap()[1];
                assert!(cell.contains('/') && cell.ends_with("/2026"), "{cell}");
            }
        }
    }
}

#[test]
fn excel_export_with_trailing_empty_columns() {
    let mut s = String::from("Name,City,Amount,,,,\r\n");
    for i in 0..30 {
        s += &format!("Person{i},Town{},{}.5,,,,\r\n", i % 4, i);
    }
    expect(&s, "csv", ",", 7);
}

#[test]
fn semicolon_with_decimal_commas_and_dates() {
    let mut s = String::from("Item;Date;Price\n");
    for i in 0..30 {
        s += &format!("Item{i};{}/{}/2026;{},5\n", 1 + i % 12, 1 + i % 28, i);
    }
    expect(&s, "csv", ";", 3);
}

#[test]
fn tab_file_with_dates_and_commas_in_values() {
    let mut s = String::from("Name\tDate\tScore\n");
    for i in 0..30 {
        s += &format!(
            "Smith, John{i}\t{}/{}/2026\t{}\n",
            1 + i % 12,
            1 + i % 28,
            i
        );
    }
    expect(&s, "txt", "\t", 3);
}

#[test]
fn single_column_of_dates_stays_one_column() {
    let mut s = String::new();
    for i in 0..30 {
        s += &format!("{}/{}/2026\n", 1 + i % 12, 1 + i % 28);
    }
    let d = open(&s, "csv");
    assert_eq!(d.col_count(), 1);
}

#[test]
fn sparse_pipe_file() {
    let mut s = String::new();
    for i in 0..20 {
        s += &format!("A{i}|{}/{}/2026|||||||\n", 1 + i % 12, 1 + i % 28);
    }
    expect(&s, "txt", "|", 9);
}

#[test]
fn blank_rows_inside_a_sparse_file_and_all_empty_rows() {
    // Rows with no value at all between the filled ones do not change the reading.
    let mut s = String::new();
    for i in 0..20 {
        s += &format!(
            "{},{}/{}/2026{}\n",
            1000 + i,
            1 + i % 12,
            1 + i % 28,
            ",".repeat(15)
        );
        if i % 5 == 0 {
            s += &format!("{}\n", ",".repeat(16));
        }
    }
    expect(&s, "csv", ",", 17);
    // A file of nothing but empty cells is not taken for a sparse table and does not fail.
    let empty = format!("{}\n", ",".repeat(16)).repeat(10);
    let d = open(&empty, "csv");
    assert!(d.col_count() >= 1);
}
