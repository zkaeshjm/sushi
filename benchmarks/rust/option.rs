fn main() {
    let mut total: i64 = 0;
    for i in 0..=19_999_999i64 {
        let maybe: Option<i64> = Some(i);
        let maybe = if i % 2 == 0 { None } else { maybe };
        match maybe {
            Some(value) => total = total.wrapping_add(value).wrapping_add(1),
            None => total = total.wrapping_add(i).wrapping_add(2),
        }
    }
    println!("{total}");
}
