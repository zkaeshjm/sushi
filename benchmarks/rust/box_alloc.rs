struct Blob {
    a: i64,
    b: i64,
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=1_999_999i64 {
        let b = Box::new(Blob { a: i, b: 3 });
        if i % 4 == 0 {
            let v = *b;
            total = total.wrapping_add(v.a);
        }
        total = total.wrapping_add(1);
    }
    println!("{total}");
}
