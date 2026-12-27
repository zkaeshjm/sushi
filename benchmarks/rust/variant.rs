#[derive(Clone, Copy)]
enum Datum {
    Empty,
    Single(i64),
    Pair(i64, i64),
}

fn score(item: Datum) -> i64 {
    match item {
        Datum::Empty => 3,
        Datum::Single(value) => value.wrapping_add(5),
        Datum::Pair(first, second) => first.wrapping_add(second),
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=7_999_999i64 {
        let mut item = Datum::Empty;
        if i % 3 == 1 {
            item = Datum::Single(i);
        } else if i % 3 == 2 {
            item = Datum::Pair(i, 1);
        }
        total = total.wrapping_add(score(item));
    }
    println!("{total}");
}
