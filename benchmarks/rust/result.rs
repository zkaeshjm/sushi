fn divide_safe(a: i64, b: i64) -> Result<i64, i64> {
    if b == 0 {
        return Err(100);
    }
    Ok(a / b)
}

fn compute(value: i64) -> i64 {
    match divide_safe(value, value % 4) {
        Ok(quotient) => quotient + 1,
        Err(problem) => problem,
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=3_999_999i64 {
        total = total.wrapping_add(compute(i));
    }
    println!("{total}");
}
