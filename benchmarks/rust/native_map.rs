use std::collections::HashMap;

fn main() {
    let mut values = HashMap::new();
    for i in 1_i64..=20_000 {
        values.insert(i, i * 2);
    }
    for i in 1_i64..=20_000 {
        values.insert(i, i * 3);
    }
    let looked_up: i64 = (1_i64..=20_000)
        .map(|i| *values.get(&i).expect("inserted key"))
        .sum();
    let misses = (20_001_i64..=40_000)
        .filter(|key| !values.contains_key(key))
        .count();
    for i in (2_i64..=20_000).step_by(2) {
        values.remove(&i);
    }
    let total: i64 = values.iter().map(|(key, value)| key + value).sum();
    println!("{}", total + looked_up);
    println!("{}", values.len());
    println!("{misses}");
}
