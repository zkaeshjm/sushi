#[derive(Clone, Copy)]
enum Tag {
    Alpha,
    Beta(i64),
}

fn class_of(input: Option<Tag>) -> i64 {
    match input {
        Some(Tag::Alpha) => 1,
        Some(Tag::Beta(value)) if value > 100 => 2,
        Some(Tag::Beta(value)) => value,
        None => 0,
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=4_999_999i64 {
        let mut input: Option<Tag> = None;
        if i % 4 == 1 {
            input = Some(Tag::Alpha);
        } else if i % 4 == 2 {
            input = Some(Tag::Beta(i));
        } else if i % 4 == 3 {
            input = Some(Tag::Beta(7));
        }
        total = total.wrapping_add(class_of(input));
    }
    println!("{total}");
}
