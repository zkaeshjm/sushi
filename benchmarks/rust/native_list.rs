fn main() {
    let mut values = Vec::with_capacity(0);
    for i in 1_i64..=50_000 {
        values.push(i);
    }
    for value in &mut values {
        *value += 1;
    }
    let total: i64 = values.iter().sum();
    let indexed_total: i64 = (0_i64..50_000)
        .map(|i| values[((i * 7_919) % 50_000) as usize])
        .sum();
    println!("{}", total + indexed_total);
    for _ in 0..1_000 {
        values.pop();
    }
    println!("{}", values.len());
    let labels: Vec<String> = (1_i64..=2_000).map(|i| i.to_string()).collect();
    println!("{}", labels.len());
}
