fn stage_one(value: i64) -> Result<i64, i64> {
    if value % 5 == 0 {
        return Err(value % 7);
    }
    if value % 5 == 1 {
        return Err(value % 11 + 1);
    }
    Ok(value + 2)
}

fn stage_two(value: i64) -> Result<i64, i64> {
    let first_result = match stage_one(value) {
        Ok(value) => value,
        Err(problem) => return Err(problem + 100),
    };
    let second_result = match stage_one(first_result + 1) {
        Ok(value) => value,
        Err(problem) => return Err(problem + 200),
    };
    Ok(first_result + second_result)
}

fn compute(value: i64) -> i64 {
    match stage_two(value) {
        Ok(outcome) => outcome,
        Err(problem) => problem,
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=2_999_999i64 {
        total = total.wrapping_add(compute(i));
    }
    println!("{total}");
}
