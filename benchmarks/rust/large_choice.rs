#[derive(Clone, Copy)]
enum Wide {
    V0(i64, i64),
    V1(i64, i64, i64),
    V2(i64, i64, i64, i64),
    V3(i64, i64),
    V4(i64, i64, i64),
    V5(i64),
    V6(i64, i64),
    V7(i64, i64, i64, i64, i64),
}

fn eval(item: Wide) -> i64 {
    match item {
        Wide::V0(a, b) => a.wrapping_add(b),
        Wide::V1(a, b, c) => a.wrapping_add(b).wrapping_add(c),
        Wide::V2(a, b, c, d) => a.wrapping_add(b).wrapping_add(c).wrapping_add(d),
        Wide::V3(a, b) => a.wrapping_add(b).wrapping_add(1),
        Wide::V4(a, b, c) => a.wrapping_add(b).wrapping_add(c).wrapping_add(2),
        Wide::V5(a) => a.wrapping_add(3),
        Wide::V6(a, b) => a.wrapping_add(b).wrapping_add(4),
        Wide::V7(a, b, c, d, e) => a
            .wrapping_add(b)
            .wrapping_add(c)
            .wrapping_add(d)
            .wrapping_add(e),
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=2_999_999i64 {
        let mut item = Wide::V0(i, 1);
        if i % 8 == 1 {
            item = Wide::V1(i, 2, 3);
        } else if i % 8 == 2 {
            item = Wide::V2(i, 4, 5, 6);
        } else if i % 8 == 3 {
            item = Wide::V3(i, 7);
        } else if i % 8 == 4 {
            item = Wide::V4(i, 8, 9);
        } else if i % 8 == 5 {
            item = Wide::V5(i);
        } else if i % 8 == 6 {
            item = Wide::V6(i, 10);
        } else if i % 8 == 7 {
            item = Wide::V7(i, 11, 12, 13, 14);
        }
        total = total.wrapping_add(eval(item));
    }
    println!("{total}");
}
