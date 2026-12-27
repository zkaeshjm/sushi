enum Inner {
    Blank,
    Value(i64),
}

enum Middle {
    Wrap(Inner),
    Two(Inner, Inner),
}

enum Outer {
    Hold(Middle, Option<Inner>),
    Gone,
}

fn evaluate(outer: Outer) -> i64 {
    match outer {
        Outer::Hold(Middle::Wrap(Inner::Value(x)), extra) => match extra {
            Some(Inner::Value(y)) => x.wrapping_add(y),
            Some(Inner::Blank) => x.wrapping_add(1),
            None => x.wrapping_add(2),
        },
        Outer::Hold(Middle::Two(Inner::Value(a), Inner::Value(b)), Some(Inner::Blank)) => {
            a.wrapping_add(b)
        }
        Outer::Hold(Middle::Two(Inner::Value(a), Inner::Blank), None) => a.wrapping_add(3),
        Outer::Hold(Middle::Two(Inner::Blank, Inner::Blank), None) => 4,
        Outer::Hold(_, _) => 5,
        Outer::Gone => 0,
    }
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=2_999_999i64 {
        let mut outer = Outer::Gone;
        if i % 4 == 0 {
            outer = Outer::Hold(Middle::Wrap(Inner::Value(i)), Some(Inner::Value(2)));
        } else if i % 4 == 1 {
            outer = Outer::Hold(Middle::Wrap(Inner::Value(i)), None);
        } else if i % 4 == 2 {
            outer = Outer::Hold(
                Middle::Two(Inner::Value(i), Inner::Value(3)),
                Some(Inner::Blank),
            );
        } else if i % 4 == 3 {
            outer = Outer::Hold(Middle::Two(Inner::Value(i), Inner::Blank), None);
        }
        total = total.wrapping_add(evaluate(outer));
    }
    println!("{total}");
}
