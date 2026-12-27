#[derive(Clone, Copy)]
enum Small {
    S0(i64),
    S1(i64),
    S2(i64),
}

fn eval(item: Small) -> i64 {
    match item {
        Small::S0(x) => x,
        Small::S1(x) => x.wrapping_add(1),
        Small::S2(x) => x.wrapping_add(2),
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=9_999_999i64 {
        let mut item = Small::S0(i);
        if i % 3 == 1 {
            item = Small::S1(i);
        } else if i % 3 == 2 {
            item = Small::S2(i);
        }
        total = total.wrapping_add(eval(item));
    }
    println!("{total}");
}
